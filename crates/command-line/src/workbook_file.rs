use std::borrow::Cow;
use std::fs::File;
use std::path::Path;

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{BlockCell, CellOffset, Problem, ProblemCode};
use sheetwrite_xlsx::{
    Error, Limits, PlacedBlock, ProblemKind, Skipped, SkippedEffect, Visibility, WorkbookReader,
};

use crate::arguments::FileArguments;
use crate::cell_content::CellContent;
use crate::formula_text::TypedFormulas;
use crate::report::{ExitStatus, Failure};

/// Everything the program knows of a workbook, held in memory.
#[derive(Debug)]
pub(crate) struct WorkbookFile {
    pub(crate) name: String,
    pub(crate) sheets: Vec<FileSheet>,
    /// What belongs to no sheet and is not read.
    pub(crate) skipped: Vec<Skipped>,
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

    pub(crate) fn has_formula_with(&self, function: &str) -> bool {
        let call = format!("{function}(");
        self.sheets
            .iter()
            .flat_map(FileSheet::cells)
            .any(|(_, cell)| {
                let BlockCell::Formula(formula) = cell else {
                    return false;
                };
                formula.text().to_uppercase().contains(&call)
            })
    }

    pub(crate) fn formula_count(&self) -> usize {
        self.sheets.iter().map(|sheet| sheet.counts.formulas).sum()
    }
}

fn read_workbook(path: &Path, limits: &Limits) -> Result<WorkbookFile, Error> {
    let mut workbook = WorkbookReader::open(File::open(path)?, limits)?;
    let mut skipped = workbook.skipped().to_vec();
    skipped.extend(workbook.problems().map(not_kept));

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

            read.skipped = cells.skipped().to_vec();
            read.skipped.extend(cells.problems().iter().map(not_kept));
        }

        read.measure();
        sheets.push(read);
    }

    Ok(WorkbookFile {
        name: path.display().to_string(),
        sheets,
        skipped,
    })
}

/// What the reader kept in another form counts as not read.
const fn not_kept(problem: &sheetwrite_xlsx::Problem) -> Skipped {
    let (name, effect) = match problem.kind {
        ProblemKind::RichText => ("formats inside a text", SkippedEffect::NoFormula),
        ProblemKind::PhoneticText => ("phonetic guides", SkippedEffect::NoFormula),
        ProblemKind::UnknownFormat => (
            "formats this program doesn't know",
            SkippedEffect::NoFormula,
        ),
        ProblemKind::NamedStyle => ("links to named styles", SkippedEffect::NoFormula),
        ProblemKind::Apostrophe => ("apostrophes before a text", SkippedEffect::NoFormula),
        ProblemKind::DateText => ("dates in an unknown form", SkippedEffect::AnyFormula),
        ProblemKind::UnknownError => ("unknown error values", SkippedEffect::AnyFormula),
        ProblemKind::DataTable => ("what-if data tables", SkippedEffect::AnyFormula),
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
