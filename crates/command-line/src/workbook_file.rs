use std::borrow::Cow;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{BlockCell, CellOffset, Problem, ProblemCode};
use sheetwrite_xlsx::{
    DefinedName, Error, Limits, PlacedBlock, ProblemKind, Skipped, SkippedEffect, Visibility,
    WorkbookReader,
};

use crate::arguments::FileArguments;
use crate::cell_content::CellContent;
use crate::formula_text::TypedFormulas;
use crate::formula_tokens::WrittenReference;
use crate::report::{ExitStatus, Failure};

/// Everything the program knows of a workbook, held in memory.
#[derive(Debug)]
pub(crate) struct WorkbookFile {
    pub(crate) name: String,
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
    pub(crate) counts: CellCounts,
    blocks: Vec<PlacedBlock>,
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

    /// `written` is a name as formulas spell it: `Data`, or `'It''s'` in quotes.
    fn index_of(&self, written: &str) -> Option<usize> {
        let quoted = written.strip_prefix('\'');
        let name = match quoted.and_then(|name| name.strip_suffix('\'')) {
            Some(inner) => inner.replace("''", "'"),
            None => written.to_owned(),
        };

        self.0.get(&name.to_lowercase()).copied()
    }
}

fn read_workbook(path: &Path, limits: &Limits) -> Result<WorkbookFile, Error> {
    let mut workbook = WorkbookReader::open(File::open(path)?, limits)?;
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
            counts: CellCounts::default(),
            blocks: Vec::new(),
        };

        if let Some(mut cells) = workbook.sheet(index)? {
            let mut formulas = TypedFormulas::default();
            while let Some(block) = cells.next_block(&mut formulas)? {
                read.blocks.push(block);
            }

            let hidden_rows = cells
                .hidden_rows()
                .iter()
                .map(|[first, last]| last - first + 1);
            let hidden_count: u32 = hidden_rows.sum();
            read.skipped = cells.skipped().to_vec();
            read.skipped.extend(not_calculated(
                "hidden rows",
                usize_from_u32(hidden_count),
                SkippedEffect::FormulasWith(&["SUBTOTAL", "AGGREGATE"]),
            ));
            read.skipped.extend(cells.problems().iter().map(not_kept));
        }

        let on_sheet = table_sheets.iter().filter(|place| **place == index);
        read.skipped.extend(not_calculated(
            "tables",
            on_sheet.count(),
            SkippedEffect::AnyFormula,
        ));
        read.measure();
        sheets.push(read);
    }

    Ok(WorkbookFile {
        name: path.display().to_string(),
        sheets,
        skipped,
        own_names,
    })
}

/// Excel keeps print areas, print titles and filters under names of its own.
fn is_excels_own(defined: &DefinedName) -> bool {
    defined.name.to_ascii_lowercase().starts_with("_xlnm.")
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
    };

    Skipped {
        name: Cow::Borrowed(name),
        count: problem.count,
        effect,
    }
}

impl FileSheet {
    /// The cells that hold something, block by block.
    pub(crate) fn cells(&self) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
        self.blocks.iter().flat_map(cells_of)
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

fn cells_of(placed: &PlacedBlock) -> impl Iterator<Item = (CellPos, BlockCell<'_>)> {
    let size = placed.block.size();
    let content = placed.block.content();
    let first = placed.first;

    (0..size.columns.get())
        .flat_map(move |column| (0..size.rows.get()).map(move |row| CellOffset { row, column }))
        .filter_map(move |offset| {
            let cell = content?.cell(offset)?;
            if matches!(cell, BlockCell::Blank) {
                return None;
            }

            Some((moved(first, offset.row, offset.column)?, cell))
        })
}

/// The last cell that a formula fills. The file leaves the others blank here.
fn last_filled_by(at: CellPos, cell: BlockCell<'_>) -> CellPos {
    let BlockCell::Formula(formula) = cell else {
        return at;
    };

    formula
        .held_spill()
        .and_then(|size| moved(at, size.rows.get() - 1, size.columns.get() - 1))
        .unwrap_or(at)
}

fn moved(from: CellPos, rows: u32, columns: u32) -> Option<CellPos> {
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
