use std::io::{self, Read, Write};
use std::path::Path;

use serde::Serialize;
use sheetwrite_document::{
    apply_edits, edits_from_json, Edit, EditOptions, EditStatus, Problem, ProblemCode,
};

use crate::arguments::EditArguments;
use crate::calculation::Calculation;
use crate::cell_content::CellContent;
use crate::edited_workbook::FileEdits;
use crate::recalculate::ChangedResults;
use crate::report::{
    counted, write_json_line, write_problems, ExitStatus, Failure, Outcome, ProblemList, Report,
};
use crate::saved_workbook::SaveTarget;
use crate::workbook_file::WorkbookFile;

/// What a list of edits does to the workbook.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EditReport {
    file: String,
    /// `null` when nothing was saved.
    saved_to: Option<String>,
    status: &'static str,
    problems: ProblemList,
    /// Of the edits themselves, when there are too many to name each.
    omitted_problem_count: u32,
    written_count: usize,
    omitted_written_count: usize,
    written: Vec<WrittenCell>,
    results: ChangedResults,
}

/// A cell that holds something else after the edits, in the form that edits take.
#[derive(Debug, Serialize)]
struct WrittenCell {
    cell: String,
    before: CellContent,
    after: CellContent,
}

pub(crate) fn run(asked: &EditArguments) -> Result<Outcome, Failure> {
    let source = &asked.calculation.source;
    let target = SaveTarget::of(source, &asked.save)?;
    let edits = read_edits(&asked.edits)?;
    let mut workbook = WorkbookFile::open(source)?;

    let result = apply_edits(edits, FileEdits(&mut workbook), &EditOptions::default());
    let mut problems = result.problems.as_slice().to_vec();
    let omitted_counts = result.effects.omitted_counts;
    if result.status == EditStatus::Refused {
        return Err(Failure::new(ExitStatus::Refused, problems));
    }

    let headers = changed_headers(&workbook);
    if !headers.is_empty() {
        return Err(Failure::new(ExitStatus::Refused, headers));
    }

    let protected = protected_sheets(&workbook);
    if !protected.is_empty() && !asked.ignore_protection {
        return Err(Failure::new(ExitStatus::Refused, protected));
    }

    problems.extend(unchecked_content(&workbook));
    let calculation = Calculation::of(&workbook, &asked.calculation)
        .map_err(|reasons| Failure::new(ExitStatus::Refused, reasons))?;
    problems.extend(calculation.warnings_after_edits());

    let is_changed = result.status == EditStatus::Changed;
    let saved_to = match target {
        Some(place) if is_changed => Some(place.save(&workbook, &calculation)?),
        Some(place) => place.save_unchanged(&workbook)?,
        None => None,
    };

    let mut others = written_cells(&workbook);
    let written: Vec<_> = others.by_ref().take(asked.calculation.limit).collect();
    let omitted_written_count = others.count();
    let report = EditReport {
        file: workbook.name.clone(),
        saved_to,
        status: if is_changed { "changed" } else { "unchanged" },
        problems: ProblemList(problems),
        omitted_problem_count: omitted_counts.problems.unwrap_or(0),
        written_count: written.len() + omitted_written_count,
        omitted_written_count,
        written,
        results: ChangedResults::of(&calculation, asked.calculation.limit),
    };

    Ok(Outcome {
        status: ExitStatus::Done,
        report: Box::new(report),
        missing_zone: calculation.missing_zone,
    })
}

fn read_edits(path: &Path) -> Result<Vec<Edit>, Failure> {
    let is_standard_input = path.as_os_str() == "-";
    let text = if is_standard_input {
        let mut typed = String::new();
        io::stdin().read_to_string(&mut typed).map(|_| typed)
    } else {
        std::fs::read_to_string(path)
    };

    let list = text.map_err(|error| {
        let message = format!("{}: {error}", path.display());
        let problem = Problem::new(ProblemCode::FileAccess, message);
        Failure::new(ExitStatus::FileFailed, vec![problem])
    })?;
    edits_from_json(&list)
        .map_err(|problems| Failure::new(ExitStatus::WrongArguments, problems.as_slice().to_vec()))
}

/// A table keeps the names of its columns outside the cells too. Excel repairs a workbook in which
/// the two differ.
fn changed_headers(workbook: &WorkbookFile) -> Vec<Problem> {
    let of_sheets = workbook.sheets.iter().filter_map(|sheet| {
        let mut headers = sheet.table_headers.iter();
        let mut changed = sheet.changed_cells().map(|(at, _)| at);
        let found = changed.find(|at| headers.any(|header| header.contains(*at)));
        found.map(|at| sheet.location_of(at))
    });
    of_sheets
        .map(|location| {
            let message = "The cell names a column of a table, which can't be changed here yet.";
            let problem = Problem::new(ProblemCode::EditNotSupported, message).at(location);
            problem.with_hint("Rename the column in Excel.")
        })
        .collect()
}

fn protected_sheets(workbook: &WorkbookFile) -> Vec<Problem> {
    let mut problems = Vec::new();
    for sheet in &workbook.sheets {
        let has_edits = sheet.changed_cells().next().is_some();
        let mut codes = sheet.problems.iter().map(|problem| problem.code);
        let is_protected = codes.any(|code| code == ProblemCode::SheetProtectionNotRead);
        if has_edits && is_protected {
            let message = format!("The sheet {} is protected.", sheet.name);
            let problem = Problem::new(ProblemCode::Protected, message);
            problems.push(problem.with_hint("Write to another sheet, or use --ignore-protection."));
        }
    }

    problems
}

/// What Excel would check or renew, and this program can't.
fn unchecked_content(workbook: &WorkbookFile) -> Vec<Problem> {
    let mut problems = Vec::new();
    for sheet in &workbook.sheets {
        if sheet.changed_cells().next().is_none() {
            continue;
        }

        let unread = sheet.problems.iter();
        for rules in unread.filter(|problem| problem.code == ProblemCode::EditRulesNotRead) {
            let message = format!(
                "{} The edits on the sheet {} were not checked against this.",
                rules.message, sheet.name
            );
            problems.push(Problem::new(ProblemCode::NotChecked, message));
        }
    }

    let mut codes = workbook.problems.iter().map(|problem| problem.code);
    let has_pivots = codes.any(|code| code == ProblemCode::PivotTableNotRead);
    if has_pivots && workbook.has_edits() {
        let message = "Pivot tables keep their own copy of the cells, which stays as it was.";
        let problem = Problem::new(ProblemCode::NotChecked, message);
        problems.push(problem.with_hint("Refresh the pivot tables in Excel."));
    }

    problems
}

/// Without the cells of a written block that held the same before.
fn written_cells(workbook: &WorkbookFile) -> impl Iterator<Item = WrittenCell> + '_ {
    workbook.sheets.iter().flat_map(|sheet| {
        sheet.changed_cells().filter_map(move |(at, cell)| {
            let before = CellContent::input_of(sheet.cell_in_file(at));
            let after = CellContent::input_of(cell);
            (before != after).then(|| WrittenCell {
                cell: sheet.location_of(at).to_string(),
                before,
                after,
            })
        })
    })
}

fn shown(content: &CellContent) -> String {
    if *content == CellContent::Blank {
        "(blank)".to_owned()
    } else {
        content.to_string()
    }
}

impl Report for EditReport {
    fn write_text(&self, output: &mut dyn Write) -> io::Result<()> {
        for WrittenCell {
            cell,
            before,
            after,
        } in &self.written
        {
            writeln!(output, "{cell}: {} -> {}", shown(before), shown(after))?;
        }

        if self.omitted_written_count > 0 {
            writeln!(output, "and {} more (--limit)", self.omitted_written_count)?;
        }

        self.results.write_text(output)?;
        write_problems(&self.problems.0, output)?;
        if self.omitted_problem_count > 0 {
            writeln!(output, "and {} more problems", self.omitted_problem_count)?;
        }

        match &self.saved_to {
            Some(path) if self.status == "unchanged" => {
                writeln!(
                    output,
                    "The cells hold this already. Saved to {path} as it was."
                )
            }
            Some(path) => writeln!(
                output,
                "{} written. Saved to {path}.",
                counted(self.written_count, "cell")
            ),
            None if self.status == "unchanged" => {
                writeln!(output, "The cells hold this already. Nothing to save.")
            }
            None => writeln!(
                output,
                "{} would be written. Nothing was saved (--output or --in-place).",
                counted(self.written_count, "cell")
            ),
        }
    }

    fn write_json(&self, output: &mut dyn Write) -> io::Result<()> {
        write_json_line(self, output)
    }
}
