use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{A1Reference, BlockCell, Problem, ProblemCode};
use sheetwrite_engine::CellStore;
use sheetwrite_xlsx::SkippedEffect;

use crate::arguments::CalculationArguments;
use crate::cell_content::CellContent;
use crate::moment::{stop_clock_at, Moment};
use crate::sheet_size::sizes_of_sheets;
use crate::workbook_file::{FileSheet, WorkbookFile};

/// How far the clock is moved to find results that follow it: days back to files of the nineties,
/// and forward. Each step also draws new random numbers.
const CLOCK_STEPS_IN_DAYS: [f64; 8] = [0.37, 1.5, -1.0, 40.0, -400.0, -3_000.0, -10_000.0, 4_000.0];

/// Style 0 is the default; styles don't change a result.
const NO_STYLE: u32 = 0;

/// Every formula of a workbook with the result of the file and ours.
#[derive(Debug)]
pub(crate) struct Calculation<'a> {
    pub(crate) moment: Moment,
    pub(crate) seed: u64,
    /// By sheet, then by row and column.
    pub(crate) formulas: Vec<CalculatedFormula<'a>>,
    /// The cells of each circle of formulas.
    pub(crate) circles: Vec<Vec<A1Reference>>,
}

#[derive(Debug)]
pub(crate) struct CalculatedFormula<'a> {
    pub(crate) sheet: &'a FileSheet,
    sheet_index: u32,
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
        };
        if workbook.formula_count() == 0 {
            return Ok(calculation);
        }

        let missing = missing_content(workbook);
        if !missing.is_empty() {
            return Err(missing);
        }

        let mut store = fill_store(workbook, moment, asked.seed)
            .map_err(|reason| vec![Problem::new(ProblemCode::NotCalculated, reason)])?;

        let circles = circles_of(&store.circular_references());
        calculation.formulas = compare_results(workbook, &store, &circles);

        let unknown = unknown_functions(&calculation.formulas);
        if !unknown.is_empty() {
            return Err(unknown);
        }

        find_changing_results(&mut store, &mut calculation.formulas, moment);
        calculation.circles = name_circles(workbook, &circles);
        Ok(calculation)
    }
}

/// Content that can change a result and isn't read, from the whole file.
struct MissingContent<'a> {
    name: &'a str,
    count: u32,
    /// Empty for what belongs to the workbook.
    sheet_names: Vec<&'a str>,
}

fn missing_content(workbook: &WorkbookFile) -> Vec<Problem> {
    let of_workbook = workbook.skipped.iter().map(|content| (content, None));
    let of_sheets = workbook.sheets.iter().flat_map(|sheet| {
        let name = Some(sheet.name.as_str());
        sheet.skipped.iter().map(move |content| (content, name))
    });

    let mut found: Vec<MissingContent<'_>> = Vec::new();
    for (content, sheet_name) in of_workbook.chain(of_sheets) {
        let can_change_results = match content.effect {
            SkippedEffect::NoFormula => false,
            SkippedEffect::FormulasWith { function } => workbook.has_formula_with(function),
            SkippedEffect::AnyFormula => true,
        };
        if !can_change_results {
            continue;
        }

        match found.iter_mut().find(|known| known.name == content.name) {
            Some(known) => {
                known.count = known.count.saturating_add(content.count);
                known.sheet_names.extend(sheet_name);
            }
            None => found.push(MissingContent {
                name: &content.name,
                count: content.count,
                sheet_names: sheet_name.into_iter().collect(),
            }),
        }
    }

    found.iter().map(MissingContent::to_problem).collect()
}

impl MissingContent<'_> {
    fn to_problem(&self) -> Problem {
        let place = if self.sheet_names.is_empty() {
            String::new()
        } else {
            format!(" (on {})", self.sheet_names.join(", "))
        };
        let message = format!(
            "The results may depend on {}{place}, which this program can't read yet.",
            self.name
        );

        Problem::new(ProblemCode::NotCalculated, message).in_places(self.count)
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

/// `#NAME?` where the file has a result means that this engine lacks a function: a macro, an
/// add-in or a new one of Excel. Whatever reads the cell is wrong then too.
fn unknown_functions(formulas: &[CalculatedFormula<'_>]) -> Vec<Problem> {
    let is_unknown = |formula: &&CalculatedFormula<'_>| {
        formula.kind == ResultKind::Different && formula.calculated.is_unknown_name()
    };
    let mut unknown = formulas.iter().filter(is_unknown);
    let Some(first) = unknown.next() else {
        return Vec::new();
    };

    let message = format!(
        "{} uses something this program doesn't know, so it and its readers can't be calculated.",
        first.text
    );
    let count = u32_from_usize(unknown.count() + 1);
    let problem = Problem::new(ProblemCode::UnknownFunction, message)
        .at(first.location())
        .in_places(count);
    vec![problem]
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
