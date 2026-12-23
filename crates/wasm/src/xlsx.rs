//! Excel workbooks into the sheets of a store.

use std::io::Cursor;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_engine::files::xlsx::{
    FoundValue, ImportError, ImportOptions, Limits, LoadProblem, LoadRefusal, LoadedWorkbook,
    ProblemKind,
};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::csv::lost_cells;
use crate::javascript::javascript_error;

fn failure(error: ImportError) -> JsError {
    javascript_error(match error {
        ImportError::File(fault) => format!("file {fault}"),
        ImportError::Sheet(name, refusal) => {
            let reason = match refusal {
                LoadRefusal::TooManyCells { rows_that_fit } => {
                    return javascript_error(format!("rows {rows_that_fit}"));
                }
                LoadRefusal::OutOfMemory => "OutOfMemory",
                LoadRefusal::LostCells { read, stored } => {
                    return javascript_error(lost_cells(read, stored));
                }
            };
            format!("sheet {reason} {name}")
        }
        ImportError::TooManyFilledCells => "cells".to_owned(),
        ImportError::Store(reason) => format!("store {reason}"),
    })
}

const NONE: u32 = u32::MAX;

/// The number that JavaScript knows a problem by.
const fn problem_code(kind: ProblemKind) -> u32 {
    match kind {
        ProblemKind::RichText => 0,
        ProblemKind::PhoneticText => 1,
        ProblemKind::DateText => 2,
        ProblemKind::UnknownError => 3,
        ProblemKind::DataTable => 4,
        ProblemKind::UnknownFormat => 5,
        ProblemKind::NamedStyle => 6,
        ProblemKind::Apostrophe => 7,
        ProblemKind::MacroName => 8,
        ProblemKind::ProgramLink => 9,
        ProblemKind::UnknownTotal => 10,
        ProblemKind::OverlappingArray => 11,
    }
}

fn spell_problem(problem: LoadProblem) -> [String; 4] {
    let mut at = String::new();
    let mut text = String::new();
    let (kind, detail) = match problem {
        LoadProblem::Name(name) => ("name", name),
        LoadProblem::Table(name) => ("table", name),
        LoadProblem::LinkedWorkbook(address) => ("linkedWorkbook", address),
        LoadProblem::LinkedValues(sheet) => ("linkedValues", sheet),
        LoadProblem::SpillRoom(sheet) => ("spillRoom", sheet),
        LoadProblem::Formula {
            sheet,
            cell,
            text: formula,
        } => {
            at = cell;
            text = formula;
            ("formula", sheet)
        }
    };
    [kind.to_owned(), detail, at, text]
}

/// First row, first column, last row, last column.
pub(crate) fn parse_area(area: &[u32]) -> Result<Area, JsError> {
    let cell = |row: u32, column: u32| {
        Some(CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        })
    };
    let parsed = match *area {
        [top, left, bottom, right] => cell(top, left).zip(cell(bottom, right)),
        _ => None,
    };
    let (first, last) = parsed.ok_or_else(|| JsError::new("not an area of a sheet"))?;
    Ok(Area::new(first, last))
}

/// Values of cells, before any store has them.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct XlsxValues {
    places: Vec<u32>,
    numbers: Vec<f64>,
    texts: Vec<String>,
}

#[wasm_bindgen]
impl XlsxValues {
    /// Four numbers for each cell: its row, its column, its cell format in the file, and its kind:
    /// 0 for a number, 1 for TRUE or FALSE, 2 for a text, 3 for an error.
    #[wasm_bindgen(js_name = places)]
    #[must_use]
    pub fn places(&self) -> Vec<u32> {
        self.places.clone()
    }

    /// The number of each cell; 1 for TRUE, and 0 for texts and errors.
    #[wasm_bindgen(js_name = numbers)]
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        self.numbers.clone()
    }

    /// The text of each cell of kind 2 or 3, in order.
    #[wasm_bindgen(js_name = texts)]
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        self.texts.clone()
    }
}

/// A workbook that was read and isn't in a store yet. It holds the cells itself, so `free` leaves
/// no trace.
#[wasm_bindgen]
#[derive(Debug)]
pub struct XlsxImport {
    workbook: LoadedWorkbook,
}

#[wasm_bindgen]
impl XlsxImport {
    /// Reads the bytes of an `.xlsx` file. `filled_cells_max` is the most cells of all sheets that
    /// have a value, a formula or a format.
    #[wasm_bindgen(constructor)]
    pub fn new(file: Vec<u8>, filled_cells_max: usize) -> Result<Self, JsError> {
        let options = ImportOptions {
            filled_cells_max,
            limits: Limits::default(),
            keeps_markup: true,
        };
        let workbook = LoadedWorkbook::read(Cursor::new(file), &options).map_err(failure)?;
        Ok(Self { workbook })
    }

    #[wasm_bindgen(js_name = sheetNames)]
    #[must_use]
    pub fn sheet_names(&self) -> Vec<String> {
        self.workbook.sheet_names().map(str::to_owned).collect()
    }

    /// Rows, then columns of each sheet.
    #[wasm_bindgen(js_name = sheetSizes)]
    #[must_use]
    pub fn sheet_sizes(&self) -> Vec<u32> {
        let sizes = self.workbook.sheet_sizes();
        sizes
            .flat_map(|size| <[usize; 2]>::from(size).map(u32_from_usize))
            .collect()
    }

    /// The settings of a sheet's rows, six numbers for each run of rows with the same: the first
    /// and the last row, the height in points or -1, its cell format or -1, the outline level, and
    /// the sum of 1 if the height was set by hand, 2 if hidden, 4 if the group beside it is closed.
    #[wasm_bindgen(js_name = rowSettings)]
    #[must_use]
    pub fn row_settings(&self, sheet: usize) -> Vec<f64> {
        let runs = self.workbook.rows(sheet).iter();
        runs.flat_map(|run| {
            let is_custom = run.height.is_some_and(|height| height.is_custom);
            let marks = u32::from(is_custom)
                | (u32::from(run.is_hidden) << 1)
                | (u32::from(run.is_collapsed) << 2);
            [
                f64::from(run.rows.first()),
                f64::from(run.rows.last()),
                run.height.map_or(-1.0, |height| height.points),
                run.style.map_or(-1.0, f64::from),
                f64::from(run.outline_level),
                f64::from(marks),
            ]
        })
        .collect()
    }

    /// The values in an area of a sheet, in no fixed order; formulas aren't among them.
    #[wasm_bindgen(js_name = valuesIn)]
    pub fn values_in(&self, sheet: usize, area: &[u32]) -> Result<XlsxValues, JsError> {
        let mut values = XlsxValues::default();
        for cell in self.workbook.values_in(sheet, parse_area(area)?) {
            let (kind, number, text) = match cell.value {
                FoundValue::Number(number) => (0, number, None),
                FoundValue::Bool(is_true) => (1, f64::from(u8::from(is_true)), None),
                FoundValue::Text(text) => (2, 0.0, Some(text)),
                FoundValue::Error(text) => (3, 0.0, Some(text.to_owned())),
            };
            values
                .places
                .extend([cell.at.0, cell.at.1, cell.format, kind]);
            values.numbers.push(number);
            values.texts.extend(text);
        }

        Ok(values)
    }

    /// Whether a formula stands in an area of a sheet.
    #[wasm_bindgen(js_name = hasFormulaIn)]
    pub fn has_formula_in(&self, sheet: usize, area: &[u32]) -> Result<bool, JsError> {
        Ok(self.workbook.has_formula_in(sheet, parse_area(area)?))
    }

    /// Takes the cells of an area out of a sheet: values, formulas and formats.
    #[wasm_bindgen(js_name = clear)]
    pub fn clear(&mut self, sheet: usize, area: &[u32]) -> Result<(), JsError> {
        self.workbook.clear(sheet, parse_area(area)?);
        Ok(())
    }

    /// The part of a sheet without its rows, for what the engine doesn't read. Empty the second
    /// time.
    #[wasm_bindgen(js_name = takeMarkup)]
    pub fn take_markup(&mut self, sheet: usize) -> Vec<u8> {
        self.workbook.take_markup(sheet)
    }

    /// The bits of the modules to load before `fill`, so that every spill is calculated then.
    #[wasm_bindgen(js_name = modulesForSpills)]
    #[must_use]
    pub fn modules_for_spills(&self) -> u32 {
        self.workbook.modules_for_spills()
    }

    /// How many styles `fill` takes.
    #[wasm_bindgen(js_name = formatCount)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn format_count(&self) -> u32 {
        self.workbook.format_count()
    }

    /// What was read but couldn't be kept as the file has it, five numbers each: the sheet, what it
    /// is (see `problem_code`), the row and column of the first cell with it, and how often. The
    /// largest number stands for no sheet and no cell.
    #[wasm_bindgen(js_name = problems)]
    #[must_use]
    pub fn problems(&self) -> Vec<u32> {
        let problems = self.workbook.problems();
        problems
            .flat_map(|(sheet, problem)| {
                let first = problem.cell;
                [
                    sheet.map_or(NONE, u32_from_usize),
                    problem_code(problem.kind),
                    first.map_or(NONE, |cell| cell.row.index()),
                    first.map_or(NONE, |cell| cell.col.index()),
                    problem.count,
                ]
            })
            .collect()
    }

    /// How many cells of each sheet have a value, a formula or a format of their own in the file,
    /// those that `clear` took out too.
    #[wasm_bindgen(js_name = cellCounts)]
    #[must_use]
    pub fn cell_counts(&self) -> Vec<u32> {
        self.workbook.cell_counts().map(u32_from_usize).collect()
    }

    /// The row and column of each array formula entered with Ctrl+Shift+Enter that fills several
    /// cells of a sheet, in turn.
    #[wasm_bindgen(js_name = oldArrays)]
    #[must_use]
    pub fn old_arrays(&self, sheet: usize) -> Vec<u32> {
        let places = self.workbook.old_arrays(sheet).iter();
        places.flat_map(|place| <[u32; 2]>::from(*place)).collect()
    }

    /// The row and column of each formula of a sheet to mark in `spillHolders`, in turn.
    #[wasm_bindgen(js_name = spillHolders)]
    #[must_use]
    pub fn spill_holders(&self, sheet: usize) -> Vec<u32> {
        let places = self.workbook.spill_holders(sheet);
        places.flat_map(<[u32; 2]>::from).collect()
    }

    /// Each column of a sheet with each cell format that its cells have, in turn.
    #[wasm_bindgen(js_name = columnFormats)]
    #[must_use]
    pub fn column_formats(&self, sheet: usize) -> Vec<u32> {
        let formats = self.workbook.column_formats(sheet);
        formats.flat_map(<[u32; 2]>::from).collect()
    }

    /// Gives the cells to `sheets` of `store`, which hold nothing yet; the largest number leaves
    /// a sheet of the file out. `styles` has the store's style of each cell format of the file.
    /// Returns what the store couldn't take: in turn what it is, its name or cell, and the
    /// text of a formula.
    #[wasm_bindgen(js_name = fill)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: the copies of the arrays are Rust's"
    )]
    pub fn fill(
        self,
        store: &mut CellStore,
        sheets: Vec<u32>,
        styles: Vec<u32>,
    ) -> Result<Vec<String>, JsError> {
        let wanted = sheets
            .into_iter()
            .map(|sheet| (sheet != NONE).then_some(sheet));
        let sheets: Vec<_> = wanted.collect();
        let filled = self.workbook.fill(&mut store.0, &sheets, &styles);
        let problems = filled.map_err(failure)?.into_iter();
        Ok(problems.flat_map(spell_problem).collect())
    }
}
