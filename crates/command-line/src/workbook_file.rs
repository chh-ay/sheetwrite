use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{
    name_key, sheet_name_key, Area, Axis, CellPos, Col, Lines, NameKey, Row, SheetNameKey,
};
use sheetwrite_document::{
    A1Reference, BlockCell, BlockFormula, BlockSize, CellBlock, CellOffset, ChangeRefusal, Problem,
    ProblemCode, SheetArea, SheetProtection, Style,
};
use sheetwrite_engine::Workbook;
use sheetwrite_xlsx::{
    DefinedName, Error, ErrorKind, Excess, Limits, PivotAreas, PlacedBlock, RowSettings,
    Visibility, WorkbookReader,
};

use crate::arguments::FileArguments;
use crate::cell_content::CellContent;
use crate::formula_text::TypedFormulas;
use crate::report::{ExitStatus, Failure};

const PIECE_ROWS: u32 = 65_536;
const PIECE_COLUMNS: u32 = 16;

/// Its place in the file's list of cell formats. The first is that of cells without one.
pub(crate) type FormatNumber = u32;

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
    pub(crate) problems: Vec<Problem>,
    /// The formats of cells by their number; empty unless the file was opened for an edit.
    pub(crate) formats: Vec<Style>,
    /// The names that formulas may use because the workbook defines them.
    pub(crate) own_names: FxHashSet<NameKey>,
}

#[derive(Debug)]
pub(crate) struct FileSheet {
    pub(crate) name: String,
    pub(crate) visibility: Visibility,
    pub(crate) problems: Vec<Problem>,
    pub(crate) protection: Option<SheetProtection>,
    /// Without those that the file has no settings for.
    pub(crate) column_formats: Vec<(Lines, FormatNumber)>,
    /// Only of rows with a format of their own, from the top down. No two hold the same row.
    pub(crate) row_formats: Vec<(Lines, FormatNumber)>,
    /// The smallest area with every value and formula; `None` for an empty sheet.
    pub(crate) used_area: Option<Area>,
    /// The same before any edit.
    pub(crate) used_area_in_file: Option<Area>,
    pub(crate) counts: CellCounts,
    /// The rows with the column names of its tables.
    pub(crate) table_headers: Vec<Area>,
    /// Only known when the file was opened for an edit.
    pub(crate) pivot_areas: PivotAreas,
    /// The areas that a formula of the sheet fills, by the file.
    pub(crate) filled_areas: Vec<FilledArea>,
    /// The blocks that start in the same column, from the top down. No two hold the same cell.
    block_columns: Vec<Vec<PlacedBlock>>,
    /// The cells that edits wrote or cleared. They stand in place of those in the blocks.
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
        Self::open_for(Purpose::Reading, source)
    }

    /// Also finds what an edit must leave alone.
    pub(crate) fn open_for_edit(source: &FileArguments) -> Result<Self, Failure> {
        Self::open_for(Purpose::Editing, source)
    }

    fn open_for(purpose: Purpose, source: &FileArguments) -> Result<Self, Failure> {
        let limits = if source.trust_file {
            Limits::NONE
        } else {
            Limits::default()
        };

        read_workbook(&source.file, &limits, purpose).map_err(|error| {
            let mut problem = error.to_problem();
            problem.message = format!("{}: {}", source.file.display(), problem.message);
            Failure::new(ExitStatus::FileFailed, vec![problem])
        })
    }

    pub(crate) fn sheet_named(&self, name: &str) -> Result<&FileSheet, Problem> {
        Ok(&self.sheets[self.place_of_sheet(name)?])
    }

    pub(crate) fn place_of_sheet(&self, name: &str) -> Result<usize, Problem> {
        let wanted = sheet_name_key(name);
        let mut sheets = self.sheets.iter();
        let found = sheets.position(|sheet| sheet_name_key(&sheet.name) == wanted);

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
                .map(|(index, sheet)| (sheet_name_key(&sheet.name), index))
                .collect(),
        )
    }

    pub(crate) fn formula_count(&self) -> usize {
        self.sheets.iter().map(|sheet| sheet.counts.formulas).sum()
    }
}

#[derive(Debug)]
pub(crate) struct SheetIndexes(FxHashMap<SheetNameKey, usize>);

impl SheetIndexes {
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
        self.0.get(&sheet_name_key(name)).copied()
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
            max: limits.inflated_bytes_max,
            actual: file_size,
        })
        .into());
    }

    Ok(std::fs::read(path)?)
}

#[derive(Clone, Copy)]
enum Purpose {
    Reading,
    Editing,
}

fn read_workbook(path: &Path, limits: &Limits, purpose: Purpose) -> Result<WorkbookFile, Error> {
    let bytes = read_bytes(path, limits)?;
    let mut workbook = WorkbookReader::open(Cursor::new(bytes.as_slice()), limits)?;
    workbook.keep_filled_values();
    let mut problems: Vec<Problem> = workbook.problems().cloned().collect();
    problems.extend(names_and_links_not_read(&workbook));
    let own_names = names_defined_by(&workbook);
    let table_sheets: Vec<usize> = workbook.tables().iter().map(|table| table.sheet).collect();

    let listed = workbook.sheets().to_vec();
    let mut sheets = Vec::with_capacity(listed.len());
    for (index, sheet) in listed.into_iter().enumerate() {
        let mut read = FileSheet {
            name: sheet.name,
            visibility: sheet.visibility,
            problems: Vec::new(),
            protection: None,
            column_formats: Vec::new(),
            row_formats: Vec::new(),
            used_area: None,
            used_area_in_file: None,
            counts: CellCounts::default(),
            table_headers: table_headers_on(&workbook, index),
            pivot_areas: match purpose {
                Purpose::Editing => workbook.pivot_areas(index),
                Purpose::Reading => PivotAreas::default(),
            },
            filled_areas: Vec::new(),
            block_columns: Vec::new(),
            changed: BTreeMap::new(),
            written_blocks: Vec::new(),
        };

        if let Some(mut cells) = workbook.sheet(index)? {
            let mut formulas = TypedFormulas::default();
            while let Some(block) = cells.next_block(&mut formulas)? {
                read.add_block(block);
            }

            read.find_filled_areas(&formulas.old_arrays);
            read.problems = cells.problems().to_vec();
            read.protection = cells.protection().cloned();
            let columns = cells.columns().iter();
            read.column_formats = columns.map(|run| (run.columns, run.style)).collect();
            let rows = cells.rows().iter();
            let row_formats = rows.filter_map(|run| Some((run.rows, run.style?)));
            read.row_formats = row_formats.collect();
            read.problems.extend(hidden_rows(cells.rows()));
        }

        let on_sheet = table_sheets.iter().filter(|place| **place == index);
        read.problems.extend(not_calculated(
            ProblemCode::CalculationContentNotRead,
            "Tables can't be read here.",
            on_sheet.count(),
        ));
        read.measure();
        read.used_area_in_file = read.used_area;
        sheets.push(read);
    }

    let formats = match purpose {
        Purpose::Editing => formats_of(&workbook),
        Purpose::Reading => Vec::new(),
    };
    Ok(WorkbookFile {
        name: path.display().to_string(),
        bytes,
        sheets,
        problems,
        formats,
        own_names,
    })
}

fn formats_of<F: Read + Seek>(workbook: &WorkbookReader<F>) -> Vec<Style> {
    let numbers = 0..workbook.cell_format_count();
    numbers
        .map(|number| workbook.cell_format(number).unwrap_or_default())
        .collect()
}

fn names_and_links_not_read<F: Read + Seek>(workbook: &WorkbookReader<F>) -> Vec<Problem> {
    let names = workbook.names();
    let excels_own_count = names.iter().filter(|name| is_excels_own(name)).count();
    let not_read = [
        (
            ProblemCode::CalculationContentNotRead,
            "Defined names can't be read here.",
            names.len() - excels_own_count,
        ),
        // A formula that uses one directly has a name that this program doesn't know.
        (
            ProblemCode::ExcelNameNotRead,
            "Print areas, print titles and filter ranges can't be read here.",
            excels_own_count,
        ),
        (
            ProblemCode::CalculationContentNotRead,
            "Links to other workbooks can't be read here.",
            workbook.linked_workbooks().len(),
        ),
    ];
    not_read
        .into_iter()
        .filter_map(|(code, message, count)| not_calculated(code, message, count))
        .collect()
}

/// `None` for a blank cell without a format of its own.
fn formatted_cell(block: &CellBlock, offset: CellOffset) -> Option<(BlockCell<'_>, FormatNumber)> {
    let content = block.content().and_then(|cells| cells.cell(offset));
    let styles = block.styles().and_then(|numbers| numbers.style(offset));
    let (cell, format) = (
        content.unwrap_or(BlockCell::Blank),
        styles.unwrap_or_default(),
    );
    let is_plain = matches!(cell, BlockCell::Blank) && format == 0;
    (!is_plain).then_some((cell, format))
}

/// Excel keeps print areas, print titles and filters under names of its own.
fn is_excels_own(defined: &DefinedName) -> bool {
    defined.name.to_ascii_lowercase().starts_with("_xlnm.")
}

fn table_headers_on<F: Read + Seek>(workbook: &WorkbookReader<F>, sheet_index: usize) -> Vec<Area> {
    let tables = workbook.tables().iter();
    tables
        .filter(|table| table.sheet == sheet_index && !table.table.hides_header)
        .map(|table| {
            let (first, last) = (table.area().first(), table.area().last());
            let end = CellPos {
                row: first.row,
                col: last.col,
            };
            Area::new(first, end)
        })
        .collect()
}

fn names_defined_by<F: Read + Seek>(workbook: &WorkbookReader<F>) -> FxHashSet<NameKey> {
    let defined_names = workbook.names().iter();
    let names = defined_names
        .filter(|defined| !is_excels_own(defined))
        .map(|defined| defined.name.as_str());
    let tables = workbook.tables().iter();
    let table_names = tables.map(|table| table.table.name.as_str());
    // Formulas refer to a linked workbook by its number, `[1]` for the first.
    let links =
        (1..=workbook.linked_workbooks().len()).map(|number| name_key(&format!("[{number}]")));

    names
        .chain(table_names)
        .map(name_key)
        .chain(links)
        .collect()
}

fn hidden_rows(runs: &[RowSettings]) -> Option<Problem> {
    let hidden = runs.iter().filter(|run| run.hides_cells());
    let count: u32 = hidden.map(|run| run.rows.count()).sum();

    not_calculated(
        ProblemCode::HiddenRowsNotRead,
        "Hidden rows can't be read here.",
        usize_from_u32(count),
    )
}

/// Content that was read but that the engine doesn't get yet, so formulas with it can't be
/// calculated.
fn not_calculated(code: ProblemCode, message: &str, count: usize) -> Option<Problem> {
    (count > 0).then(|| Problem::new(code, message).in_places(u32_from_usize(count)))
}

/// Whether the areas together hold every cell of `whole`.
fn is_covered(whole: Area, areas: &[Area]) -> bool {
    let mut left = vec![whole];
    for area in areas {
        let rest = left.into_iter().flat_map(|part| part.without(*area));
        left = rest.collect();
    }

    left.is_empty()
}

/// The file has no ids that last, so a sheet's place in the list serves as one.
pub(crate) fn id_of_sheet(index: usize) -> String {
    format!("sheet-{index}")
}

impl WorkbookFile {
    /// Takes over the cells of these areas from the edited workbook.
    pub(crate) fn take_over(
        &mut self,
        edited: &mut Workbook,
        areas: &[SheetArea],
    ) -> Result<(), ChangeRefusal> {
        for (index, sheet) in self.sheets.iter_mut().enumerate() {
            let id = id_of_sheet(index);
            let on_sheet = areas.iter().filter(|cells| cells.sheet_id.as_str() == id);
            for cells in on_sheet.flat_map(pieces_of) {
                sheet.take_over(cells.area, edited.typed_content(&cells)?);
            }
            sheet.finish_changes();
        }

        Ok(())
    }

    pub(crate) fn has_edits(&self) -> bool {
        self.sheets.iter().any(|sheet| !sheet.changed.is_empty())
    }
}

/// What the file saved in a cell that a formula in another one fills.
pub(crate) struct FilledCell<'a> {
    pub(crate) at: CellPos,
    pub(crate) value: BlockCell<'a>,
    pub(crate) formula_at: CellPos,
}

impl FileSheet {
    fn add_block(&mut self, placed: PlacedBlock) {
        let mut columns = self.block_columns.iter_mut();
        let is_below = |blocks: &&mut Vec<PlacedBlock>| {
            let first = blocks.first();
            first.is_some_and(|above| above.first.col == placed.first.col)
        };
        match columns.find(is_below) {
            Some(blocks) => blocks.push(placed),
            None => self.block_columns.push(vec![placed]),
        }
    }

    /// Those with a cell in the area.
    fn blocks_over(&self, area: Area) -> impl Iterator<Item = &PlacedBlock> {
        self.block_columns.iter().flat_map(move |blocks| {
            let is_above = |placed: &PlacedBlock| {
                area_of(placed).is_none_or(|own| own.last().row < area.first().row)
            };
            let below = blocks.get(blocks.partition_point(is_above)..);
            let near = below.into_iter().flatten();
            near.take_while(move |placed| placed.first.row <= area.last().row)
                .filter(move |placed| area_of(placed).is_some_and(|own| own.intersects(area)))
        })
    }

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
        let blocks = self.block_columns.iter().flatten();
        blocks.flat_map(|placed| cells_of(placed.first, &placed.block, area_of(placed)))
    }

    /// The cells as the file has them, also the blank ones with a format of their own.
    pub(crate) fn formatted_cells(
        &self,
    ) -> impl Iterator<Item = (CellPos, BlockCell<'_>, FormatNumber)> {
        let blocks = self.block_columns.iter().flatten();
        blocks.flat_map(|placed| {
            let offsets = offsets_of(&placed.block);
            let cells = offsets.filter_map(|offset| {
                let (cell, format) = formatted_cell(&placed.block, offset)?;
                let at = moved(placed.first, offset.row, offset.column)?;
                Some((at, cell, format))
            });
            let plain = placed.plain_blanks.iter();
            cells.chain(plain.map(|at| (*at, BlockCell::Blank, 0)))
        })
    }

    /// The parts of `areas` in rows with a format of their own. It counts there for the cells that
    /// the file doesn't have, before that of their column.
    pub(crate) fn row_formats_in<'a>(
        &'a self,
        areas: &'a [Area],
    ) -> impl Iterator<Item = (Area, FormatNumber)> + 'a {
        areas.iter().flat_map(|area| {
            let rows = area.lines(Axis::Row);
            let is_above = |(run, _): &(Lines, FormatNumber)| run.last() < rows.first();
            let first = self.row_formats.partition_point(is_above);
            self.row_formats[first..]
                .iter()
                .map_while(move |(run, format)| {
                    let shared = run.intersection(rows)?;
                    Some((area.with_lines(shared), *format))
                })
        })
    }

    /// The cells as the file has them, to calculate what the edits change. Where they replaced a
    /// formula, or a cell that it fills, the file's results stand in for it: they are what the
    /// other formulas read, and ours may differ.
    pub(crate) fn cells_before_edits(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        self.cells_of_file().flat_map(|(at, cell)| {
            let area = Area::new(at, last_filled_by(at, cell));
            let saved = if let BlockCell::Formula(formula) = cell {
                formula.saved()
            } else {
                None
            };
            let result = if self.has_changes_in(area) {
                saved
            } else {
                None
            };
            let filled = result.map(|_| self.filled_in(area));
            let own = std::iter::once((at, result.unwrap_or(cell)));
            own.chain(filled.into_iter().flatten())
        })
    }

    /// What the file saved in the cells that formulas fill, for the formulas that no edit replaced.
    pub(crate) fn filled_cells(&self) -> impl Iterator<Item = FilledCell<'_>> {
        self.filled_areas.iter().flat_map(|filled| {
            self.filled_in(filled.area).map(|(at, value)| FilledCell {
                at,
                value,
                formula_at: filled.area.first(),
            })
        })
    }

    /// What the file saved in those cells of the area that a formula in another one fills.
    pub(crate) fn filled_in(&self, area: Area) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        self.blocks_over(area).flat_map(move |placed| {
            let values = placed.filled.iter();
            values.flat_map(move |block| {
                let shared = area_of(placed).and_then(|own| own.intersection(area));
                cells_of(placed.first, block, shared)
            })
        })
    }

    /// All of those values at once, which is faster than asking for each area.
    pub(crate) fn filled_by_cell(&self) -> FxHashMap<CellPos, BlockCell<'_>> {
        let area = self.used_area_in_file.into_iter();
        area.flat_map(|used| self.filled_in(used)).collect()
    }

    /// The cells that the replaced formulas filled in the file and that no edit wrote.
    pub(crate) fn cells_left_by_formulas(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        let left = self.replaced_formulas().flat_map(|(at, formula)| {
            let last = last_filled_by(at, BlockCell::Formula(formula));
            self.filled_in(Area::new(at, last))
        });
        left.filter(|(at, _)| !self.is_changed(*at))
    }

    pub(crate) fn formula_at(&self, at: CellPos) -> Option<&str> {
        let BlockCell::Formula(formula) = self.cell(at) else {
            return None;
        };

        Some(formula.text())
    }

    pub(crate) fn is_changed(&self, at: CellPos) -> bool {
        self.changed.contains_key(&at)
    }

    pub(crate) fn has_changes_in(&self, area: Area) -> bool {
        let mut changed = self.changed.range(area.first()..=area.last());
        changed.any(|(at, _)| area.contains(*at))
    }

    /// What the file shows in the cell, also when a formula in another one fills it.
    pub(crate) fn shown_in_file(&self, at: CellPos) -> BlockCell<'_> {
        let own = self.cell_in_file(at);
        if !matches!(own, BlockCell::Blank) {
            return own;
        }

        let filled = self.filled_in(Area::new(at, at)).next();
        filled.map_or(BlockCell::Blank, |(_, value)| value)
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
        let found = self.blocks_over(Area::new(at, at)).find_map(|placed| {
            let offset = CellOffset {
                row: at.row.index() - placed.first.row.index(),
                column: at.col.index() - placed.first.col.index(),
            };
            placed.block.content()?.cell(offset)
        });
        found.unwrap_or(BlockCell::Blank)
    }

    /// Takes over what the cells of `area` hold after the edits, where that isn't what the file
    /// has. After the last one comes [`Self::finish_changes`].
    fn take_over(&mut self, area: Area, edited: CellBlock) {
        let block = self.written_blocks.len();
        let mut changed = Vec::new();
        for offset in offsets_of(&edited) {
            let Some(at) = moved(area.first(), offset.row, offset.column) else {
                continue;
            };
            let content = edited.content().and_then(|cells| cells.cell(offset));
            let cell = content.unwrap_or(BlockCell::Blank);
            if self.cell_in_file(at).same_source(&cell) {
                continue;
            }

            let now = if matches!(cell, BlockCell::Blank) {
                ChangedCell::Blank
            } else {
                ChangedCell::Written { block, offset }
            };
            changed.push((at, now));
        }

        if !changed.is_empty() {
            self.changed.extend(changed);
            self.written_blocks.push(edited);
        }
    }

    /// The first array entered with Ctrl+Shift+Enter of which the areas hold only a part.
    pub(crate) fn split_array(&self, areas: &[Area]) -> Option<Area> {
        let mut arrays = self.filled_areas.iter().filter(|own| own.is_old_array);
        let is_split = |own: &&FilledArea| {
            areas.iter().any(|area| area.intersects(own.area)) && !is_covered(own.area, areas)
        };
        arrays.find(is_split).map(|own| own.area)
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

/// A cleared area can be much larger than what it held, so its cells are read in parts.
fn pieces_of(cells: &SheetArea) -> impl Iterator<Item = SheetArea> + '_ {
    let rows = parts_of(cells.area.lines(Axis::Row), PIECE_ROWS);
    rows.flat_map(move |of_rows| {
        let columns = parts_of(cells.area.lines(Axis::Column), PIECE_COLUMNS);
        columns.map(move |of_columns| SheetArea {
            sheet_id: cells.sheet_id.clone(),
            area: cells.area.with_lines(of_rows).with_lines(of_columns),
        })
    })
}

fn parts_of(lines: Lines, count_max: u32) -> impl Iterator<Item = Lines> {
    let starts = (lines.first()..=lines.last()).step_by(usize_from_u32(count_max));
    starts.filter_map(move |first| {
        let count = count_max.min(lines.last() - first + 1);
        Lines::new(lines.axis(), first, count)
    })
}

fn area_of(placed: &PlacedBlock) -> Option<Area> {
    area_from(placed.first, placed.block.size())
}

/// `None` when it goes past Excel's last row or column.
pub(crate) fn area_from(first: CellPos, size: BlockSize) -> Option<Area> {
    let last = moved(first, size.rows.get() - 1, size.columns.get() - 1)?;
    Some(Area::new(first, last))
}

/// The cells of the block that hold something, in a part of its area.
fn cells_of(
    first: CellPos,
    block: &CellBlock,
    part: Option<Area>,
) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
    let content = block.content();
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

/// The last cell that a formula fills. The others are in [`FileSheet::filled_cells`].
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
