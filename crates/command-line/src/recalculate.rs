use std::io::{self, Write};

use serde::Serialize;

use crate::arguments::CalculationArguments;
use crate::calculation::{CalculatedFormula, Calculation, ResultKind};
use crate::cell_content::CellContent;
use crate::report::{write_json_line, ExitStatus, Failure, Outcome, Report};
use crate::workbook_file::WorkbookFile;

/// What a recalculation would change in the file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecalculationReport {
    file: String,
    now: String,
    seed: u64,
    formula_count: usize,
    changed_count: usize,
    /// Results that follow the clock or random numbers.
    changes_by_itself_count: usize,
    circular_count: usize,
    omitted_count: usize,
    changes: Vec<ChangedResult>,
}

#[derive(Debug, Serialize)]
struct ChangedResult {
    cell: String,
    formula: String,
    /// `null` when the file has none.
    saved: Option<CellContent>,
    calculated: CellContent,
}

pub(crate) fn run(asked: &CalculationArguments) -> Result<Outcome, Failure> {
    let workbook = WorkbookFile::open(&asked.source)?;
    let calculation = Calculation::of(&workbook, asked)
        .map_err(|problems| Failure::new(ExitStatus::Refused, problems))?;

    let count_of = |kind| {
        let formulas = calculation.formulas.iter();
        formulas.filter(|formula| formula.kind == kind).count()
    };
    let changed_count = count_of(ResultKind::Different) + count_of(ResultKind::NeverSaved);
    let changes: Vec<ChangedResult> = calculation
        .formulas
        .iter()
        .filter(|formula| matches!(formula.kind, ResultKind::Different | ResultKind::NeverSaved))
        .take(asked.limit)
        .map(ChangedResult::of)
        .collect();

    let report = RecalculationReport {
        file: workbook.name.clone(),
        now: calculation.moment.to_string(),
        seed: calculation.seed,
        formula_count: calculation.formulas.len(),
        changed_count,
        changes_by_itself_count: count_of(ResultKind::ChangesByItself),
        circular_count: count_of(ResultKind::Circular),
        omitted_count: changed_count - changes.len(),
        changes,
    };

    Ok(Outcome {
        status: ExitStatus::Done,
        report: Box::new(report),
    })
}

impl ChangedResult {
    fn of(formula: &CalculatedFormula<'_>) -> Self {
        Self {
            cell: formula.location().to_string(),
            formula: formula.text.to_owned(),
            saved: formula.saved.clone(),
            calculated: formula.calculated.clone(),
        }
    }
}

impl Report for RecalculationReport {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        for change in &self.changes {
            let ChangedResult {
                cell,
                formula,
                saved,
                calculated,
            } = change;
            match saved {
                Some(result) => writeln!(output, "{cell}: {result} -> {calculated}  {formula}")?,
                None => writeln!(output, "{cell}: no result -> {calculated}  {formula}")?,
            }
        }

        if self.omitted_count > 0 {
            writeln!(output, "and {} more (--limit)", self.omitted_count)?;
        }

        writeln!(
            output,
            "{} of {} results would change.",
            self.changed_count, self.formula_count
        )?;

        if self.changes_by_itself_count > 0 {
            writeln!(
                output,
                "{} more follow the clock or random numbers (now {}, seed {}).",
                self.changes_by_itself_count, self.now, self.seed
            )?;
        }

        if self.circular_count > 0 {
            writeln!(
                output,
                "{} are part of a circular reference; validate shows them.",
                self.circular_count
            )?;
        }

        Ok(())
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
