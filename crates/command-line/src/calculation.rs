use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, CellError, CellPos, Col, Row};
use sheetwrite_document::{A1Reference, BlockCell, Problem, ProblemCode};
use sheetwrite_engine::CellStore;

use crate::arguments::CalculationArguments;
use crate::cell_content::CellContent;
use crate::moment::{stop_clock_at, Moment};
use crate::sheet_size::sizes_of_sheets;
use crate::uncalculable::reasons_not_to_calculate;
use crate::workbook_file::{FileSheet, WorkbookFile};

/// How far the clock is moved to find results that follow it: days back to files of the nineties,
/// and forward. Each step also draws new random numbers.
const CLOCK_STEPS_IN_DAYS: [f64; 8] = [0.37, 1.5, -1.0, 40.0, -400.0, -3_000.0, -10_000.0, 4_000.0];

/// Style 0 is the default; styles don't change a result.
const NO_STYLE: u32 = 0;

/// The engine gives `#NUM!` to a cell once more formulas than this read each other in a row. Excel
/// has no such limit.
const LONGEST_CHAIN: usize = 256;

/// Every formula of a workbook with the result of the file and ours.
#[derive(Debug)]
pub(crate) struct Calculation<'a> {
    pub(crate) moment: Moment,
    pub(crate) seed: u64,
    /// By sheet, then by row and column.
    pub(crate) formulas: Vec<CalculatedFormula<'a>>,
    /// The cells of each circle of formulas.
    pub(crate) circles: Vec<Vec<A1Reference>>,
    pub(crate) spills: Vec<Spill>,
}

/// The cells that a formula fills with its result.
#[derive(Debug)]
pub(crate) struct Spill {
    pub(crate) sheet_index: usize,
    pub(crate) area: Area,
    /// Of every cell but the first.
    pub(crate) results: Vec<(CellPos, CellContent)>,
}

#[derive(Debug)]
pub(crate) struct CalculatedFormula<'a> {
    pub(crate) sheet: &'a FileSheet,
    pub(crate) sheet_index: u32,
    pub(crate) at: CellPos,
    pub(crate) text: &'a str,
    /// `None` when the file has no result.
    pub(crate) saved: Option<CellContent>,
    pub(crate) calculated: CellContent,
    pub(crate) kind: ResultKind,
}

/// How the file's result and ours compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultKind {
    Same,
    Different,
    /// It follows the clock or random numbers, so another result is no mistake.
    ChangesByItself,
    /// Excel shows the last result of such a formula, which depends on what was done before.
    Circular,
    NeverSaved,
}

impl CalculatedFormula<'_> {
    pub(crate) fn location(&self) -> A1Reference {
        A1Reference::new(Some(&self.sheet.name), Area::new(self.at, self.at))
    }
}

impl<'a> Calculation<'a> {
    /// Recalculates every formula, or says why the results could be wrong.
    pub(crate) fn of(
        workbook: &'a WorkbookFile,
        asked: &CalculationArguments,
    ) -> Result<Self, Vec<Problem>> {
        let moment = asked.now.unwrap_or_else(Moment::of_this_machine);
        let mut calculation = Self {
            moment,
            seed: asked.seed,
            formulas: Vec::new(),
            circles: Vec::new(),
            spills: Vec::new(),
        };
        if workbook.formula_count() == 0 {
            return Ok(calculation);
        }

        let reasons = reasons_not_to_calculate(workbook);
        if !reasons.is_empty() {
            return Err(reasons);
        }

        let mut store = fill_store(workbook, moment, asked.seed)
            .map_err(|reason| vec![Problem::new(ProblemCode::NotCalculated, reason)])?;

        let circles = circles_of(&store.circular_references());
        calculation.formulas = compare_results(workbook, &store, &circles);

        if let Some(chain) = possible_long_chain(&calculation.formulas) {
            return Err(vec![chain]);
        }

        calculation.spills = spills_of(workbook, &store);
        let resized = resized_arrays(workbook, &store, &calculation.spills);
        if !resized.is_empty() {
            return Err(resized);
        }

        find_changing_results(&mut store, &mut calculation.formulas, moment);
        calculation.circles = name_circles(workbook, &circles);
        Ok(calculation)
    }
}

fn fill_store(workbook: &WorkbookFile, moment: Moment, seed: u64) -> Result<CellStore, String> {
    let clock = stop_clock_at(moment).map_err(|conflict| conflict.to_string())?;
    let mut store = CellStore::for_host(clock, seed);

    // All sheets first, because a formula may read a later one.
    let sizes = sizes_of_sheets(workbook);
    for (index, (sheet, size)) in workbook.sheets.iter().zip(sizes).enumerate() {
        let (row_count, column_count) = size.as_counts();
        let number = store.new_sheet(column_count, row_count)?;
        if !store.set_sheet_name(number, &format!("sheet-{index}"), &sheet.name) {
            return Err(format!("Two sheets have the name {}.", sheet.name));
        }
    }

    store.begin_page_load();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        fill_sheet(&mut store, u32_from_usize(index), sheet);
    }
    store.commit_sources();

    Ok(store)
}

fn fill_sheet(store: &mut CellStore, sheet_index: u32, sheet: &FileSheet) {
    for (at, cell) in sheet.cells() {
        let (row, column) = (
            usize_from_u32(at.row.index()),
            usize_from_u32(at.col.index()),
        );

        match cell {
            BlockCell::Blank | BlockCell::NotLoaded => {}
            BlockCell::Number(number) => {
                store.set_number(sheet_index, row, column, number, NO_STYLE);
            }
            BlockCell::Bool(is_true) => {
                store.set_bool(sheet_index, row, column, is_true, NO_STYLE);
            }
            BlockCell::Text(text) => {
                store.set_string(sheet_index, row, column, text, NO_STYLE);
            }
            BlockCell::Error(error) => {
                let slot = u32_from_usize(error.slot());
                store.set_error(sheet_index, row, column, slot, NO_STYLE);
            }
            BlockCell::Formula(formula) => {
                store.set_formula(sheet_index, row, column, formula.text(), NO_STYLE);
            }
        }
    }
}

fn read_result(store: &CellStore, sheet_index: u32, at: CellPos) -> CellContent {
    let (row, column) = (
        usize_from_u32(at.row.index()),
        usize_from_u32(at.col.index()),
    );
    CellContent::from_engine(&store.get_cell(sheet_index, row, column))
}

/// A cell as the engine numbers it: sheet, row and column.
type EngineCell = [u32; 3];

/// The engine gives each circle as its cell count and then its cells.
fn circles_of(circles: &[u32]) -> Vec<Vec<EngineCell>> {
    let mut found = Vec::new();
    let mut rest = circles;
    while let Some((&count, after)) = rest.split_first() {
        let (cells, next) = after.split_at((usize_from_u32(count) * 3).min(after.len()));
        found.push(cells.as_chunks().0.to_vec());
        rest = next;
    }

    found
}

fn compare_results<'a>(
    workbook: &'a WorkbookFile,
    store: &CellStore,
    circles: &[Vec<EngineCell>],
) -> Vec<CalculatedFormula<'a>> {
    let circular: FxHashSet<EngineCell> = circles.iter().flatten().copied().collect();
    let mut formulas = Vec::with_capacity(workbook.formula_count());

    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let sheet_index = u32_from_usize(index);
        for (at, cell) in sheet.cells() {
            let BlockCell::Formula(formula) = cell else {
                continue;
            };

            let saved = CellContent::value_of(cell);
            let calculated = read_result(store, sheet_index, at);
            let is_circular = circular.contains(&[sheet_index, at.row.index(), at.col.index()]);
            let kind = match &saved {
                _ if is_circular => ResultKind::Circular,
                None => ResultKind::NeverSaved,
                Some(result) if result.is_same_result(&calculated) => ResultKind::Same,
                Some(_) => ResultKind::Different,
            };

            formulas.push(CalculatedFormula {
                sheet,
                sheet_index,
                at,
                text: formula.text(),
                saved,
                calculated,
                kind,
            });
        }
    }

    formulas.sort_unstable_by_key(|formula| (formula.sheet_index, formula.at));
    formulas
}

/// A new `#NUM!` may come from a chain that is too long. It may also be a true result, but the two
/// look the same, so the workbook is refused.
fn possible_long_chain(formulas: &[CalculatedFormula<'_>]) -> Option<Problem> {
    if formulas.len() <= LONGEST_CHAIN {
        return None;
    }

    let is_suspect = |formula: &&CalculatedFormula<'_>| {
        formula.calculated == CellContent::Error(CellError::Num) && formula.kind != ResultKind::Same
    };
    let suspect = formulas.iter().find(is_suspect)?;
    let message = format!(
        "This cell gives #NUM! here. If more than {LONGEST_CHAIN} formulas read each other in a \
         row up to it, that is wrong: this program can't calculate such a chain yet."
    );
    Some(Problem::new(ProblemCode::NotCalculated, message).at(suspect.location()))
}

fn spills_of(workbook: &WorkbookFile, store: &CellStore) -> Vec<Spill> {
    let mut spills = Vec::new();
    for sheet_index in 0..workbook.sheets.len() {
        let handle = u32_from_usize(sheet_index);
        // Each is its first row and column, then its last.
        for &[first_row, first_column, last_row, last_column] in
            store.spill_ranges(handle).as_chunks().0
        {
            let (Some(first), Some(last)) = (
                cell_at(first_row, first_column),
                cell_at(last_row, last_column),
            ) else {
                continue;
            };

            let rows = first_row..=last_row;
            let cells = rows.flat_map(|row| {
                (first_column..=last_column).filter_map(move |column| cell_at(row, column))
            });
            spills.push(Spill {
                sheet_index,
                area: Area::new(first, last),
                results: cells
                    .filter(|at| *at != first)
                    .map(|at| (at, read_result(store, handle, at)))
                    .collect(),
            });
        }
    }

    spills
}

pub(crate) fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

/// The place of a sheet, and a cell of it.
type SheetCell = (usize, CellPos);

/// The array formulas entered with Ctrl+Shift+Enter that fill another area here than in Excel,
/// where the area never changes. One problem for a sheet.
fn resized_arrays(workbook: &WorkbookFile, store: &CellStore, spills: &[Spill]) -> Vec<Problem> {
    let areas: FxHashMap<SheetCell, Area> = spills
        .iter()
        .map(|spill| ((spill.sheet_index, spill.area.first()), spill.area))
        .collect();

    let mut problems = Vec::new();
    for (sheet_index, sheet) in workbook.sheets.iter().enumerate() {
        let is_resized = |area: &Area| {
            let first = area.first();
            let handle = u32_from_usize(sheet_index);
            let is_blocked =
                read_result(store, handle, first) == CellContent::Error(CellError::Spill);
            let alone = Area::new(first, first);
            is_blocked || areas.get(&(sheet_index, first)).unwrap_or(&alone) != area
        };
        let old_arrays = sheet
            .filled_areas
            .iter()
            .filter(|filled| filled.is_old_array);
        let resized: Vec<Area> = old_arrays
            .map(|filled| filled.area)
            .filter(is_resized)
            .collect();

        if let Some(first) = resized.first() {
            let message = "This array formula has a result of another size than its area, which \
                           this program can't calculate yet.";
            let problem = Problem::new(ProblemCode::NotCalculated, message);
            let location = A1Reference::new(Some(&sheet.name), *first);
            problems.push(
                problem
                    .at(location)
                    .in_places(u32_from_usize(resized.len())),
            );
        }
    }

    problems
}

fn find_changing_results(
    store: &mut CellStore,
    formulas: &mut [CalculatedFormula<'_>],
    moment: Moment,
) {
    if store.always_calculated_cells().is_empty() {
        return;
    }

    let mut different: Vec<_> = formulas
        .iter_mut()
        .filter(|formula| formula.kind == ResultKind::Different)
        .collect();
    for days in CLOCK_STEPS_IN_DAYS {
        if different.is_empty() {
            return;
        }

        store.recompute_volatile(moment.serial() + days);
        different.retain_mut(|formula| {
            let now = read_result(store, formula.sheet_index, formula.at);
            let is_steady = now == formula.calculated;
            if !is_steady {
                formula.kind = ResultKind::ChangesByItself;
            }

            is_steady
        });
    }
}

fn name_circles(workbook: &WorkbookFile, circles: &[Vec<EngineCell>]) -> Vec<Vec<A1Reference>> {
    let name = |&[sheet_index, row, column]: &EngineCell| {
        let sheet = workbook.sheets.get(usize_from_u32(sheet_index))?;
        let at = CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        };
        Some(A1Reference::new(Some(&sheet.name), Area::new(at, at)))
    };

    circles
        .iter()
        .map(|cells| cells.iter().filter_map(name).collect())
        .collect()
}
