use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    A1Reference, BlockCell, BlockFormula, CellBlock, CellOffset, CellStep, Problem, ProblemCode,
};
use sheetwrite_xlsx::{
    DefinedName, Error, ErrorKind, Excess, Limit, Limits, PlacedBlock, ProblemKind, RowSettings,
    Skipped, SkippedEffect, Visibility, WorkbookReader,
};

use crate::arguments::FileArguments;
use crate::cell_content::CellContent;
use crate::formula_text::TypedFormulas;
use crate::formula_tokens::WrittenReference;
use crate::report::{ExitStatus, Failure};

/// The place of a sheet, and a cell of it.
pub(crate) type SheetCell = (usize, CellPos);

/// Everything the program knows of a workbook, held in memory.
#[derive(Debug)]
pub(crate) struct WorkbookFile {
    pub(crate) name: String,
    /// The file as it was read.
    pub(crate) bytes: Vec<u8>,
    pub(crate) sheets: Vec<FileSheet>,
    /// What belongs to no sheet and is not read.
    pub(crate) skipped: Vec<Skipped>,
    /// The names that formulas may use because the workbook defines them, in lower case.
    pub(crate) own_names: FxHashSet<String>,
}

#[derive(Debug)]
pub(crate) struct FileSheet {
    pub(crate) name: String,
    pub(crate) visibility: Visibility,
    pub(crate) skipped: Vec<Skipped>,
    /// The smallest area with every value and formula; `None` for an empty sheet.
    pub(crate) used_area: Option<Area>,
    /// The same before any edit.
    pub(crate) used_area_in_file: Option<Area>,
    pub(crate) counts: CellCounts,
    /// The rows with the column names of its tables.
    pub(crate) table_headers: Vec<Area>,
    /// The areas that a formula of the sheet fills, by the file.
    pub(crate) filled_areas: Vec<FilledArea>,
    blocks: Vec<PlacedBlock>,
    /// The cells that edits wrote or cleared. They stand in place of those in `blocks`.
    changed: BTreeMap<CellPos, ChangedCell>,
    written_blocks: Vec<CellBlock>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FilledArea {
    pub(crate) area: Area,
    /// Entered with Ctrl+Shift+Enter: the area stays, whatever the size of the result.
    pub(crate) is_old_array: bool,
}

#[derive(Clone, Copy, Debug)]
enum ChangedCell {
    Blank,
    Written {
        /// Its place in `written_blocks`.
        block: usize,
        offset: CellOffset,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CellCounts {
    pub(crate) cells: usize,
    pub(crate) formulas: usize,
    pub(crate) errors: usize,
}

impl WorkbookFile {
    pub(crate) fn open(source: &FileArguments) -> Result<Self, Failure> {
        let limits = if source.trust_file {
            Limits {
                inflated_bytes_max: u64::MAX,
                compression_ratio_max: u64::MAX,
            }
        } else {
            Limits::default()
        };

        read_workbook(&source.file, &limits).map_err(|error| {
            let mut problem = error.to_problem();
            problem.message = format!("{}: {}", source.file.display(), problem.message);
            Failure::new(ExitStatus::FileFailed, vec![problem])
        })
    }

    /// Excel compares sheet names without regard to case.
    pub(crate) fn sheet_named(&self, name: &str) -> Result<&FileSheet, Problem> {
        let wanted = name.to_lowercase();
        let found = self
            .sheets
            .iter()
            .find(|sheet| sheet.name.to_lowercase() == wanted);

        found.ok_or_else(|| {
            let names: Vec<&str> = self.sheets.iter().map(|sheet| &*sheet.name).collect();
            let message = format!("No sheet is named {name}. There are: {}.", names.join(", "));
            Problem::new(ProblemCode::SheetNotFound, message)
        })
    }

    pub(crate) fn sheet_indexes(&self) -> SheetIndexes {
        let names = self.sheets.iter().enumerate();
        SheetIndexes(
            names
                .map(|(index, sheet)| (sheet.name.to_lowercase(), index))
                .collect(),
        )
    }

    pub(crate) fn formula_count(&self) -> usize {
        self.sheets.iter().map(|sheet| sheet.counts.formulas).sum()
    }
}

/// The place of each sheet by its name in lower case.
#[derive(Debug)]
pub(crate) struct SheetIndexes(FxHashMap<String, usize>);

impl SheetIndexes {
    /// The sheet that a formula on the sheet `own_index` means. `None` when there is no such sheet.
    pub(crate) fn sheet_of(
        &self,
        reference: &WrittenReference<'_>,
        own_index: usize,
    ) -> Option<usize> {
        match reference.sheet_name {
            Some(name) => self.index_of(name),
            None => Some(own_index),
        }
    }

    fn index_of(&self, written: &str) -> Option<usize> {
        self.index_of_name(&without_quotes(written))
    }

    /// Whether the workbook has the sheet, or both sheets of `'Jan:Mar'`. Those of a linked
    /// workbook, as in `[1]Data`, aren't asked for here.
    pub(crate) fn has_all_of(&self, written: &str) -> bool {
        let names = without_quotes(written);
        names.contains('[')
            || names
                .split(':')
                .all(|name| self.index_of_name(name).is_some())
    }

    pub(crate) fn index_of_name(&self, name: &str) -> Option<usize> {
        self.0.get(&name.to_lowercase()).copied()
    }
}

/// The name that formulas spell as `Data`, or as `'It''s'` in quotes.
fn without_quotes(written: &str) -> Cow<'_, str> {
    let quoted = written.strip_prefix('\'');
    match quoted.and_then(|name| name.strip_suffix('\'')) {
        Some(inner) => Cow::Owned(inner.replace("''", "'")),
        None => Cow::Borrowed(written),
    }
}

/// A file larger than what may be unpacked from it isn't read at all.
fn read_bytes(path: &Path, limits: &Limits) -> Result<Vec<u8>, Error> {
    let file_size = std::fs::metadata(path)?.len();
    if file_size > limits.inflated_bytes_max {
        return Err(ErrorKind::TooLarge(Excess {
            limit: Limit::InflatedBytes,
            max: limits.inflated_bytes_max,
            actual: file_size,
        })
        .into());
    }

    Ok(std::fs::read(path)?)
}

fn read_workbook(path: &Path, limits: &Limits) -> Result<WorkbookFile, Error> {
    let bytes = read_bytes(path, limits)?;
    let mut workbook = WorkbookReader::open(Cursor::new(bytes.as_slice()), limits)?;
    let mut skipped = workbook.skipped().to_vec();
    skipped.extend(workbook.problems().map(not_kept));
    let own_names = names_defined_by(&workbook);
    let names = workbook.names();
    let excels_own_count = names.iter().filter(|name| is_excels_own(name)).count();
    let link_count = workbook.linked_workbooks().len();
    for (name, count, effect) in [
        (
            "defined names",
            names.len() - excels_own_count,
            SkippedEffect::AnyFormula,
        ),
        // A formula that uses one directly has a name that this program doesn't know.
        (
            "print areas, print titles and filter ranges",
            excels_own_count,
            SkippedEffect::FormulasWith(&["INDIRECT"]),
        ),
        (
            "links to other workbooks",
            link_count,
            SkippedEffect::AnyFormula,
        ),
    ] {
        skipped.extend(not_calculated(name, count, effect));
    }
    let table_sheets: Vec<usize> = workbook.tables().iter().map(|table| table.sheet).collect();

    let listed = workbook.sheets().to_vec();
    let mut sheets = Vec::with_capacity(listed.len());
    for (index, sheet) in listed.into_iter().enumerate() {
        let mut read = FileSheet {
            name: sheet.name,
            visibility: sheet.visibility,
            skipped: Vec::new(),
            used_area: None,
            used_area_in_file: None,
            counts: CellCounts::default(),
            table_headers: table_headers_on(&workbook, index),
            filled_areas: Vec::new(),
            blocks: Vec::new(),
            changed: BTreeMap::new(),
            written_blocks: Vec::new(),
        };

        if let Some(mut cells) = workbook.sheet(index)? {
            let mut formulas = TypedFormulas::default();
            while let Some(block) = cells.next_block(&mut formulas)? {
                read.blocks.push(block);
            }

            read.find_filled_areas(&formulas.old_arrays);
            read.skipped = cells.skipped().to_vec();
            read.skipped.extend(hidden_rows(cells.rows()));
            read.skipped.extend(cells.problems().iter().map(not_kept));
        }

        let on_sheet = table_sheets.iter().filter(|place| **place == index);
        read.skipped.extend(not_calculated(
            "tables",
            on_sheet.count(),
            SkippedEffect::AnyFormula,
        ));
        read.measure();
        read.used_area_in_file = read.used_area;
        sheets.push(read);
    }

    Ok(WorkbookFile {
        name: path.display().to_string(),
        bytes,
        sheets,
        skipped,
        own_names,
    })
}

/// Excel keeps print areas, print titles and filters under names of its own.
fn is_excels_own(defined: &DefinedName) -> bool {
    defined.name.to_ascii_lowercase().starts_with("_xlnm.")
}

fn table_headers_on<F: Read + Seek>(workbook: &WorkbookReader<F>, sheet_index: usize) -> Vec<Area> {
    let tables = workbook.tables().iter();
    tables
        .filter(|table| table.sheet == sheet_index && table.has_header_row)
        .map(|table| {
            let (first, last) = (table.area.first(), table.area.last());
            let end = CellPos {
                row: first.row,
                col: last.col,
            };
            Area::new(first, end)
        })
        .collect()
}

fn names_defined_by<F: Read + Seek>(workbook: &WorkbookReader<F>) -> FxHashSet<String> {
    let defined_names = workbook.names().iter();
    let names = defined_names
        .filter(|defined| !is_excels_own(defined))
        .map(|defined| &defined.name);
    let tables = workbook.tables().iter().map(|table| &table.name);
    // Formulas refer to a linked workbook by its number, `[1]` for the first.
    let links = (1..=workbook.linked_workbooks().len()).map(|number| format!("[{number}]"));

    names
        .chain(tables)
        .map(|name| name.to_lowercase())
        .chain(links)
        .collect()
}

fn hidden_rows(runs: &[RowSettings]) -> Option<Skipped> {
    let hidden = runs.iter().filter(|run| run.hides_cells());
    let count: u32 = hidden.map(|run| run.rows.count()).sum();

    not_calculated(
        "hidden rows",
        usize_from_u32(count),
        SkippedEffect::FormulasWith(&["SUBTOTAL", "AGGREGATE"]),
    )
}

/// Content that was read but that the engine doesn't get yet, so formulas with it can't be
/// calculated.
fn not_calculated(name: &'static str, count: usize, effect: SkippedEffect) -> Option<Skipped> {
    (count > 0).then(|| Skipped {
        name: Cow::Borrowed(name),
        count: u32_from_usize(count),
        effect,
    })
}

/// What the reader kept in another form counts as not read.
const fn not_kept(problem: &sheetwrite_xlsx::Problem) -> Skipped {
    let (name, effect) = match problem.kind {
        ProblemKind::RichText => ("formats inside a text", SkippedEffect::NoFormula),
        ProblemKind::PhoneticText => (
            "phonetic guides",
            SkippedEffect::FormulasWith(&["PHONETIC"]),
        ),
        ProblemKind::UnknownFormat => (
            "formats this program doesn't know",
            SkippedEffect::NoFormula,
        ),
        ProblemKind::NamedStyle => ("links to named styles", SkippedEffect::NoFormula),
        ProblemKind::Apostrophe => ("apostrophes before a text", SkippedEffect::NoFormula),
        ProblemKind::DateText => ("dates in an unknown form", SkippedEffect::AnyFormula),
        ProblemKind::UnknownError => ("unknown error values", SkippedEffect::AnyFormula),
        ProblemKind::DataTable => ("what-if data tables", SkippedEffect::AnyFormula),
        ProblemKind::MacroName => ("names of macros", SkippedEffect::AnyFormula),
        ProblemKind::ProgramLink => ("links to running programs", SkippedEffect::AnyFormula),
        ProblemKind::UnknownTotal => ("unknown totals of tables", SkippedEffect::NoFormula),
        ProblemKind::OverlappingArray => ("overlapping array formulas", SkippedEffect::AnyFormula),
    };

    Skipped {
        name: Cow::Borrowed(name),
        count: problem.count,
        effect,
    }
}

impl WorkbookFile {
    pub(crate) fn has_edits(&self) -> bool {
        self.sheets.iter().any(|sheet| !sheet.changed.is_empty())
    }
}

impl FileSheet {
    /// The cells that hold something, block by block.
    pub(crate) fn cells(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        self.cells_of_file()
            .filter(|(at, _)| !self.changed.contains_key(at))
            .chain(
                self.changed_cells()
                    .filter(|(_, cell)| !matches!(cell, BlockCell::Blank)),
            )
    }

    /// The same as the file has them.
    pub(crate) fn cells_of_file(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        let blocks = self.blocks.iter();
        blocks.flat_map(|placed| cells_of(placed, area_of(placed)))
    }

    /// Those of [`Self::cells`] in the area.
    pub(crate) fn cells_in(&self, area: Area) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        let blocks = self.blocks.iter();
        let of_file = blocks.flat_map(move |placed| {
            let shared = area_of(placed).and_then(|own| shared_area(own, area));
            cells_of(placed, shared)
        });
        let changed = self.changed.range(area.first()..=area.last());
        let of_edits = changed
            .filter(move |(at, _)| area.contains(**at))
            .map(|(at, cell)| (*at, self.changed_cell(cell)))
            .filter(|(_, cell)| !matches!(cell, BlockCell::Blank));

        of_file
            .filter(|(at, _)| !self.changed.contains_key(at))
            .chain(of_edits)
    }

    pub(crate) fn is_changed(&self, at: CellPos) -> bool {
        self.changed.contains_key(&at)
    }

    /// The formulas of the file in cells that edits wrote or cleared.
    pub(crate) fn replaced_formulas(&self) -> impl Iterator<Item = (CellPos, BlockFormula<'_>)> {
        self.changed.keys().filter_map(|at| {
            let BlockCell::Formula(formula) = self.cell_in_file(*at) else {
                return None;
            };

            Some((*at, formula))
        })
    }

    /// The cells that edits wrote or cleared, by row and column.
    pub(crate) fn changed_cells(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        let changed = self.changed.iter();
        changed.map(|(at, cell)| (*at, self.changed_cell(cell)))
    }

    pub(crate) fn location_of(&self, at: CellPos) -> A1Reference {
        A1Reference::new(Some(&self.name), Area::new(at, at))
    }

    /// The cell as edits left it.
    pub(crate) fn cell(&self, at: CellPos) -> BlockCell<'_> {
        match self.changed.get(&at) {
            Some(changed) => self.changed_cell(changed),
            None => self.cell_in_file(at),
        }
    }

    fn changed_cell(&self, changed: &ChangedCell) -> BlockCell<'_> {
        let ChangedCell::Written { block, offset } = changed else {
            return BlockCell::Blank;
        };

        let content = self.written_blocks.get(*block).and_then(CellBlock::content);
        let cell = content.and_then(|cells| cells.cell(*offset));
        cell.unwrap_or(BlockCell::Blank)
    }

    /// The cell as the file has it.
    pub(crate) fn cell_in_file(&self, at: CellPos) -> BlockCell<'_> {
        let found = self.blocks.iter().find_map(|placed| {
            let row = at.row.index().checked_sub(placed.first.row.index())?;
            let column = at.col.index().checked_sub(placed.first.col.index())?;
            let size = placed.block.size();
            if row >= size.rows.get() || column >= size.columns.get() {
                return None;
            }

            placed.block.content()?.cell(CellOffset { row, column })
        });
        found.unwrap_or(BlockCell::Blank)
    }

    /// Makes a step of an edit. The file itself stays as it is. After the last step comes
    /// [`Self::finish_changes`].
    pub(crate) fn change(&mut self, step: CellStep) {
        match step {
            CellStep::Write { area, block } => {
                let first = area.area.first();
                let written = self.written_blocks.len();
                self.changed.extend(offsets_of(&block).filter_map(|offset| {
                    let at = moved(first, offset.row, offset.column)?;
                    let block = written;
                    Some((at, ChangedCell::Written { block, offset }))
                }));
                self.written_blocks.push(*block);
            }
            CellStep::Clear(area) => {
                let cells = self.cells_in(area.area);
                let cleared: Vec<CellPos> = cells.map(|(at, _)| at).collect();
                for at in cleared {
                    self.changed.insert(at, ChangedCell::Blank);
                }
            }
        }
    }

    pub(crate) fn finish_changes(&mut self) {
        if self.changed.is_empty() {
            return;
        }

        let changed = &self.changed;
        self.filled_areas
            .retain(|filled| !changed.contains_key(&filled.area.first()));
        self.measure();
    }

    fn find_filled_areas(&mut self, old_arrays: &FxHashSet<CellPos>) {
        let areas = self.cells().filter_map(|(at, cell)| {
            let BlockCell::Formula(formula) = cell else {
                return None;
            };

            formula.held_spill()?;
            Some(FilledArea {
                area: Area::new(at, last_filled_by(at, cell)),
                is_old_array: old_arrays.contains(&at),
            })
        });
        self.filled_areas = areas.collect();
    }

    /// The text of each formula with its cell.
    pub(crate) fn formulas(&self) -> impl Iterator<Item = (CellPos, &str)> {
        self.cells().filter_map(|(at, cell)| {
            let BlockCell::Formula(formula) = cell else {
                return None;
            };

            Some((at, formula.text()))
        })
    }

    fn measure(&mut self) {
        let mut counts = CellCounts::default();
        let mut used_area: Option<Area> = None;

        for (at, cell) in self.cells() {
            counts.cells += 1;
            counts.formulas += usize::from(matches!(cell, BlockCell::Formula(_)));
            let value = CellContent::value_of(cell);
            counts.errors += usize::from(value.is_some_and(|content| content.is_error()));

            let filled = Area::new(at, last_filled_by(at, cell));
            used_area = Some(used_area.map_or(filled, |used| around(used, filled)));
        }

        self.counts = counts;
        self.used_area = used_area;
    }
}

fn area_of(placed: &PlacedBlock) -> Option<Area> {
    let size = placed.block.size();
    let last = moved(placed.first, size.rows.get() - 1, size.columns.get() - 1)?;
    Some(Area::new(placed.first, last))
}

fn shared_area(one: Area, other: Area) -> Option<Area> {
    let first = CellPos {
        row: one.first().row.max(other.first().row),
        col: one.first().col.max(other.first().col),
    };
    let last = CellPos {
        row: one.last().row.min(other.last().row),
        col: one.last().col.min(other.last().col),
    };
    (first.row <= last.row && first.col <= last.col).then(|| Area::new(first, last))
}

/// The cells of the block that hold something, in a part of its area.
fn cells_of(
    placed: &PlacedBlock,
    part: Option<Area>,
) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
    let content = placed.block.content();
    let first = placed.first;
    let offsets = part.into_iter().flat_map(move |area| {
        let rows = area.first().row.index()..=area.last().row.index();
        let columns = area.first().col.index()..=area.last().col.index();
        columns.flat_map(move |column| {
            rows.clone().map(move |row| CellOffset {
                row: row - first.row.index(),
                column: column - first.col.index(),
            })
        })
    });

    offsets.filter_map(move |offset| {
        let cell = content?.cell(offset)?;
        if matches!(cell, BlockCell::Blank) {
            return None;
        }

        Some((moved(first, offset.row, offset.column)?, cell))
    })
}

pub(crate) fn offsets_of(block: &CellBlock) -> impl Iterator<Item = CellOffset> {
    let size = block.size();
    let columns = 0..size.columns.get();
    columns.flat_map(move |column| (0..size.rows.get()).map(move |row| CellOffset { row, column }))
}

/// The last cell that a formula fills. The file leaves the others blank here.
pub(crate) fn last_filled_by(at: CellPos, cell: BlockCell<'_>) -> CellPos {
    let BlockCell::Formula(formula) = cell else {
        return at;
    };

    formula
        .held_spill()
        .and_then(|size| moved(at, size.rows.get() - 1, size.columns.get() - 1))
        .unwrap_or(at)
}

pub(crate) fn moved(from: CellPos, rows: u32, columns: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(from.row.index().checked_add(rows)?)?,
        col: Col::new(from.col.index().checked_add(columns)?)?,
    })
}

fn around(one: Area, other: Area) -> Area {
    Area::new(
        CellPos {
            row: one.first().row.min(other.first().row),
            col: one.first().col.min(other.first().col),
        },
        CellPos {
            row: one.last().row.max(other.last().row),
            col: one.last().col.max(other.last().col),
        },
    )
}
