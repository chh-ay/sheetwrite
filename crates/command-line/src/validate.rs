use std::io::{self, Write};

use serde::Serialize;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::Area;
use sheetwrite_document::address::A1Reference;
use sheetwrite_document::problem::{Problem, ProblemCode, ProblemSeverity};

use crate::arguments::CalculationArguments;
use crate::calculation::{CalculatedFormula, Calculation, ResultKind};
use crate::cell_content::CellContent;
use crate::report::{
    counted, write_json_line, write_problems, ExitStatus, Failure, Outcome, ProblemList, Report,
};
use crate::workbook_file::{last_filled_by, FilledCell, WorkbookFile};

/// Cells of a circle that a message names.
const NAMED_CELLS_MAX: usize = 5;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ValidationReport {
    file: String,
    formula_count: usize,
    /// Whether the results were compared with a calculation. The problems say why not.
    is_calculated: bool,
    omitted_count: usize,
    problems: ProblemList,
}

pub(crate) fn run(asked: &CalculationArguments) -> Result<Outcome, Failure> {
    let workbook = WorkbookFile::open(&asked.source)?;
    let (is_calculated, mut problems, missing_zone) = match Calculation::of(&workbook, asked) {
        Ok(calculation) => (true, problems_of(&calculation), calculation.missing_zone),
        Err(reasons) => (false, reasons, None),
    };
    problems.extend(cell_errors(&workbook));

    let is_fine = problems
        .iter()
        .all(|problem| problem.severity == ProblemSeverity::Info);
    let omitted_count = problems.len().saturating_sub(asked.limit);
    problems.truncate(asked.limit);

    let formula_count = workbook.formula_count();
    let report = ValidationReport {
        file: workbook.name,
        formula_count,
        is_calculated,
        omitted_count,
        problems: ProblemList(problems),
    };

    Ok(Outcome {
        status: if is_fine {
            ExitStatus::Done
        } else {
            ExitStatus::Found
        },
        report: Box::new(report),
        missing_zone,
    })
}

fn problems_of(calculation: &Calculation<'_>) -> Vec<Problem> {
    let circles = calculation.circles.iter().filter_map(|cells| circle(cells));
    let never_saved = calculation
        .formulas
        .iter()
        .filter(|formula| formula.kind == ResultKind::NeverSaved);
    let different = calculation
        .formulas
        .iter()
        .filter(|formula| formula.kind == ResultKind::Different)
        .map(different_result);

    circles
        .chain(without_results(never_saved))
        .chain(different)
        .collect()
}

fn circle(cells: &[A1Reference]) -> Option<Problem> {
    let first = cells.first()?.clone();
    let named: Vec<String> = cells
        .iter()
        .take(NAMED_CELLS_MAX)
        .map(ToString::to_string)
        .collect();
    let more = if cells.len() > named.len() {
        " and others"
    } else {
        ""
    };
    let message = format!(
        "A formula reads its own result, through {}{more}.",
        named.join(", ")
    );

    let problem = Problem::new(ProblemCode::CircularReference, message);
    Some(problem.at(first).in_places(u32_from_usize(cells.len())))
}

fn without_results<'a>(
    mut formulas: impl Iterator<Item = &'a CalculatedFormula<'a>>,
) -> Option<Problem> {
    let first = formulas.next()?;
    let count = u32_from_usize(formulas.count() + 1);
    let message = "The program that wrote the file saved no results for its formulas.";

    let problem = Problem::new(ProblemCode::NoSavedResult, message);
    Some(problem.at(first.location()).in_places(count))
}

fn different_result(formula: &CalculatedFormula<'_>) -> Problem {
    let saved = formula.saved.as_ref().unwrap_or(&CellContent::Blank);
    let message = format!(
        "{} gives {}, but the file has {}.",
        formula.text,
        shown(&formula.calculated),
        shown(saved)
    );

    Problem::new(ProblemCode::SavedResultDiffers, message).at(formula.location())
}

fn shown(content: &CellContent) -> String {
    match content {
        CellContent::Blank => "nothing".to_owned(),
        CellContent::Text(text) | CellContent::Formula(text) => format!("\"{text}\""),
        CellContent::Number(_) | CellContent::Logical(_) | CellContent::Error(_) => {
            content.to_string()
        }
    }
}

/// The errors in the file. One problem stands for equal errors directly below each other, unless
/// they come from formulas that fill several cells: then each formula has its own.
fn cell_errors(workbook: &WorkbookFile) -> Vec<Problem> {
    let mut problems = Vec::new();
    for sheet in &workbook.sheets {
        let own = sheet.cells().map(|(at, value)| FilledCell {
            at,
            value,
            formula_at: at,
        });
        let mut errors: Vec<_> = own
            .chain(sheet.filled_cells())
            .filter_map(|cell| {
                let error = CellContent::value_of(cell.value).filter(CellContent::is_error)?;
                Some((cell, error))
            })
            .collect();
        errors.sort_unstable_by_key(|(cell, _)| (cell.at.col, cell.at.row));

        let runs = errors.chunk_by(|(above, one), (below, other)| {
            let is_below = above.at.row.index() + 1 == below.at.row.index();
            let is_one_formula = above.formula_at == below.formula_at;
            above.at.col == below.at.col
                && is_below
                && one == other
                && (is_one_formula || stands_alone(above) && stands_alone(below))
        });
        for run in runs {
            let [(first, error), ..] = run else {
                continue;
            };
            let last = run.last().map_or(first.at, |(cell, _)| cell.at);
            let message = match sheet.formula_at(first.formula_at) {
                Some(formula) => format!("{formula} shows {error}."),
                None => format!("{error} was entered."),
            };

            let problem = Problem::new(ProblemCode::CellError, message)
                .at(A1Reference::new(
                    Some(&sheet.name),
                    Area::new(first.at, last),
                ))
                .in_places(u32_from_usize(run.len()));
            problems.push(problem);
        }
    }

    problems
}

/// Whether no formula fills the cell from another one, and its own fills no others.
fn stands_alone(cell: &FilledCell<'_>) -> bool {
    cell.formula_at == cell.at && last_filled_by(cell.at, cell.value) == cell.at
}

impl Report for ValidationReport {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        write_problems(&self.problems.0, output)?;
        if self.omitted_count > 0 {
            writeln!(output, "and {} more (--limit)", self.omitted_count)?;
        }

        if self.problems.0.is_empty() {
            let formulas = counted(self.formula_count, "formula");
            writeln!(output, "No problems in {formulas}.")?;
        }

        Ok(())
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
