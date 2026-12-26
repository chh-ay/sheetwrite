use std::io::{self, Write};

use serde::Serialize;
use sheetwrite_base::place::Area;
use sheetwrite_document::address::A1Reference;

use crate::arguments::RecalculationArguments;
use crate::calculation::{CalculatedFormula, Calculation, ResultKind};
use crate::cell_content::CellContent;
use crate::report::{write_json_line, ExitStatus, Failure, Outcome, Report};
use crate::saved_workbook::SaveTarget;
use crate::workbook_file::WorkbookFile;

/// What a recalculation changes in the file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RecalculationReport {
    file: String,
    /// `null` when nothing was saved.
    saved_to: Option<String>,
    #[serde(flatten)]
    results: ChangedResults,
}

/// The results that differ from those in the file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangedResults {
    now: String,
    seed: u64,
    formula_count: usize,
    changed_count: usize,
    /// Results that differ in the last digits alone, which `changes` leaves out.
    other_last_digits_count: usize,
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
    /// For an array, whose first cell has the two results above.
    #[serde(flatten)]
    areas: Option<FilledAreas>,
}

/// The cells that a formula fills by the file, and now.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FilledAreas {
    saved_area: String,
    area: String,
}

pub(crate) fn run(asked: &RecalculationArguments) -> Result<Outcome, Failure> {
    let source = &asked.calculation.source;
    let target = SaveTarget::of(source, &asked.save)?;
    let workbook = WorkbookFile::open(source)?;
    let calculation = Calculation::of(&workbook, &asked.calculation)
        .map_err(|problems| Failure::new(ExitStatus::Refused, problems))?;

    let saved_to = match target {
        Some(place) => Some(place.save(&workbook, &calculation)?),
        None => None,
    };
    let report = RecalculationReport {
        file: workbook.name.clone(),
        saved_to: saved_to.clone(),
        results: ChangedResults::of(&calculation, asked.calculation.limit),
    };

    Ok(Outcome {
        status: ExitStatus::Done,
        report: Box::new(report),
        missing_zone: calculation.missing_zone,
        saved_to,
    })
}

impl ChangedResults {
    pub(crate) fn of(calculation: &Calculation<'_>, limit: usize) -> Self {
        let count_of = |kind| {
            let formulas = calculation.formulas.iter();
            formulas.filter(|formula| formula.kind == kind).count()
        };
        let changed_count = count_of(ResultKind::Different) + count_of(ResultKind::NeverSaved);
        let is_changed = |formula: &&CalculatedFormula<'_>| {
            matches!(formula.kind, ResultKind::Different | ResultKind::NeverSaved)
        };
        let changed = calculation.formulas.iter().filter(is_changed);
        let changes: Vec<ChangedResult> = changed.take(limit).map(ChangedResult::of).collect();

        Self {
            now: calculation.moment.to_string(),
            seed: calculation.seed,
            formula_count: calculation.formulas.len(),
            changed_count,
            other_last_digits_count: count_of(ResultKind::OtherLastDigits),
            changes_by_itself_count: count_of(ResultKind::ChangesByItself),
            circular_count: count_of(ResultKind::Circular),
            omitted_count: changed_count - changes.len(),
            changes,
        }
    }

    pub(crate) fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        for change in &self.changes {
            let ChangedResult {
                cell,
                formula,
                saved,
                calculated,
                areas,
            } = change;
            match saved {
                Some(result) => write!(output, "{cell}: {result} -> {calculated}  {formula}")?,
                None => write!(output, "{cell}: no result -> {calculated}  {formula}")?,
            }
            match areas {
                Some(FilledAreas { saved_area, area }) if saved_area == area => {
                    writeln!(output, "  (array in {area})")?;
                }
                Some(FilledAreas { saved_area, area }) => {
                    writeln!(output, "  (array in {saved_area} -> {area})")?;
                }
                None => writeln!(output)?,
            }
        }

        if self.omitted_count > 0 {
            writeln!(output, "and {} more (--limit)", self.omitted_count)?;
        }

        writeln!(
            output,
            "{} of {} results differ from the file.",
            self.changed_count, self.formula_count
        )?;

        if self.other_last_digits_count > 0 {
            writeln!(
                output,
                "{} more differ only in the last digits.",
                self.other_last_digits_count
            )?;
        }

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
                "{} are part of a circular reference and stay as they are; validate shows them.",
                self.circular_count
            )?;
        }

        Ok(())
    }
}

impl ChangedResult {
    fn of(formula: &CalculatedFormula<'_>) -> Self {
        let own_cell = Area::new(formula.at, formula.at);
        let is_array = formula.saved_area != own_cell || formula.area != own_cell;
        let in_text = |area| A1Reference::new(Some(&formula.sheet.name), area).to_string();

        Self {
            cell: formula.location().to_string(),
            formula: formula.text.to_owned(),
            saved: formula.saved.clone(),
            calculated: formula.calculated.clone(),
            areas: is_array.then(|| FilledAreas {
                saved_area: in_text(formula.saved_area),
                area: in_text(formula.area),
            }),
        }
    }
}

impl Report for RecalculationReport {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        self.results.write_text(output)?;
        match &self.saved_to {
            Some(path) => writeln!(output, "Saved to {path}."),
            None => Ok(()),
        }
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
