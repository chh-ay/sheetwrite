use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    change_problem, edits_from_json, A1Reference, BlockCell, CellInputs, ClearedPart,
    CopiedContent, CopiedParts, Edit, EditOptions, EditStatus, NewIds, Problem, ProblemCode,
    ProblemSeverity, SheetArea,
};

use crate::arguments::EditArguments;
use crate::calculation::{Calculation, Spill, Start};
use crate::cell_content::CellContent;
use crate::cell_formats::misread_cells;
use crate::opened_workbook::{open, unlock};
use crate::recalculate::ChangedResults;
use crate::report::{counted, write_json_line, ExitStatus, Failure, Outcome, ProblemList, Report};
use crate::saved_workbook::SaveTarget;
use crate::sheet_size::{rooms_for_formats, ReachedCells};
use crate::workbook_file::{area_from, id_of_sheet, FileSheet, WorkbookFile};

const PROBLEMS_LISTED_MAX: usize = 1_000;

const STANDARD_INPUT: &str = "-";
const UNLOCK_HINT: &str = "Write to an unlocked cell, or use --unlock with the name of the sheet.";

/// What a list of edits does to the workbook.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EditReport {
    file: String,
    /// `null` when nothing was saved.
    saved_to: Option<String>,
    status: &'static str,
    #[serde(flatten)]
    problems: ProblemList,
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
    let (edits, password) = read_input(asked)?;
    let mut workbook = WorkbookFile::open_for_edit(source)?;
    unlock(&mut workbook, &asked.unlock, password.as_deref())?;

    let refused = |problems| Failure::new(ExitStatus::Refused, problems);
    let not_saved: Vec<_> = (0..)
        .zip(&edits)
        .filter_map(|(index, edit)| Some(not_saved_yet(edit)?.in_edit(index)))
        .collect();
    if !not_saved.is_empty() {
        return Err(refused(not_saved));
    }

    let start = Start::of(&asked.calculation);
    let reached = reached_cells(&workbook, &edits);
    let rooms = rooms_for_formats(&workbook, &reached);
    let new_ids = NewIds::new(asked.calculation.seed);
    let mut cells = open(&workbook, &rooms, &start, new_ids).map_err(refused)?;
    let (result, changed) = cells.edit_cells(edits, &EditOptions::default());
    let problems = result.problems.into_iter().map(with_own_hint);
    let mut list = listed(problems.collect());
    if result.status == EditStatus::Refused {
        return Err(Failure::new(ExitStatus::Refused, list));
    }

    let fixed = fixed_cells(&workbook, &changed.areas);
    if !fixed.is_empty() {
        return Err(refused(fixed));
    }
    if changed.has_more {
        return Err(refused(vec![more_than_content()]));
    }
    let misread = misread_cells(&workbook, &reached, &cells, &changed.areas);
    if !misread.is_empty() {
        return Err(refused(misread));
    }
    workbook
        .take_over(&cells, &changed.areas)
        .map_err(|refusal| refused(vec![change_problem(refusal)]))?;

    let headers = changed_headers(&workbook);
    if !headers.is_empty() {
        return Err(Failure::new(ExitStatus::Refused, headers));
    }

    let unknown = unknown_locks(&workbook);
    if !unknown.is_empty() {
        return Err(refused(unknown));
    }

    list.problems.extend(unchecked_content(&workbook));
    let calculation =
        Calculation::after_edits(&workbook, start, cells.into_store()).map_err(refused)?;
    list.problems.extend(calculation.warnings_after_edits());

    // Edits can also cancel each other out. The file then keeps its own results.
    let is_changed = result.status == EditStatus::Changed && workbook.has_edits();
    let saved_to = match target {
        Some(place) if is_changed => Some(place.save(&workbook, &calculation)?),
        Some(place) => place.save_unchanged(&workbook)?,
        None => None,
    };

    let mut others = written_cells(&workbook, &calculation);
    let written: Vec<_> = others.by_ref().take(asked.calculation.limit).collect();
    let omitted_written_count = others.count();
    let report = EditReport {
        file: workbook.name.clone(),
        saved_to: saved_to.clone(),
        status: if is_changed { "changed" } else { "unchanged" },
        problems: list,
        written_count: written.len() + omitted_written_count,
        omitted_written_count,
        written,
        results: ChangedResults::of(&calculation, asked.calculation.limit),
    };

    Ok(Outcome {
        status: ExitStatus::Done,
        report: Box::new(report),
        missing_zone: calculation.missing_zone,
        saved_to,
    })
}

/// The edits, and the password if a file for it is named.
fn read_input(asked: &EditArguments) -> Result<(Vec<Edit>, Option<String>), Failure> {
    let sources = [Some(&asked.edits), asked.password_file.as_ref()];
    let is_typed = |path: &PathBuf| path.as_os_str() == STANDARD_INPUT;
    if sources.iter().all(|path| path.is_some_and(is_typed)) {
        let message = "The edits and the password can't both come from standard input.";
        let problem = Problem::new(ProblemCode::FileAccess, message);
        return Err(Failure::new(ExitStatus::WrongArguments, vec![problem]));
    }

    let edits = read_edits(&asked.edits)?;
    let password_file = asked.password_file.as_deref();
    let password = password_file.map(read_password).transpose()?;
    Ok((edits, password))
}

/// What the edits reach on each sheet. A sheet that isn't there is refused with its edit.
fn reached_cells(workbook: &WorkbookFile, edits: &[Edit]) -> Vec<ReachedCells> {
    let mut reached = vec![ReachedCells::default(); workbook.sheets.len()];
    for edit in edits {
        let (target, typed) = match edit {
            Edit::EnterText { target, .. } => (target, target.areas().to_vec()),
            Edit::WriteCells {
                target,
                values: Some(CellInputs::Unread(texts)),
                ..
            } => {
                let first = target.areas().first().map(|area| area.first());
                let pasted = first.and_then(|at| area_from(at, texts.block.size()));
                (target, pasted.into_iter().collect())
            }
            Edit::WriteCells { target, .. }
            | Edit::CopyCells { target, .. }
            | Edit::FillCells { target, .. }
            | Edit::ClearCells { target, .. }
            | Edit::SetCellStyle { target, .. }
            | Edit::InsertCells { target, .. }
            | Edit::DeleteCells { target, .. }
            | Edit::SortRows { target, .. }
            | Edit::MergeCells { target }
            | Edit::SetRowLayout { target, .. }
            | Edit::SetColumnLayout { target, .. }
            | Edit::CreateTable { target, .. }
            | Edit::ResizeTable { target, .. } => (target, Vec::new()),
            // These can write to several sheets, or name none.
            Edit::MoveCells { .. }
            | Edit::SetObject(_)
            | Edit::RemoveObject(_)
            | Edit::SetQueryResult(_)
            | Edit::TableToCells { .. }
            | Edit::SetTableRows { .. }
            | Edit::AddSheet(_)
            | Edit::UpdateSheetSettings { .. }
            | Edit::RemoveSheet { .. }
            | Edit::UpdateWorkbookSettings(_) => {
                for cells in &mut reached {
                    cells.is_written = true;
                }
                continue;
            }
        };
        let sheet = target
            .sheet_name()
            .map(|name| workbook.place_of_sheet(name));
        let Some(Ok(place)) = sheet else {
            continue;
        };

        reached[place].is_written = true;
        reached[place].typed.extend(typed);
    }
    reached
}

/// The engine can't know how this program opens a protected sheet.
fn with_own_hint(problem: Problem) -> Problem {
    if problem.code == ProblemCode::ProtectedSheet {
        problem.with_hint(UNLOCK_HINT)
    } else {
        problem
    }
}

/// The text of a file, or of standard input for `-`.
fn read_text(path: &Path) -> Result<String, Failure> {
    let text = if path.as_os_str() == STANDARD_INPUT {
        let mut typed = String::new();
        io::stdin().read_to_string(&mut typed).map(|_| typed)
    } else {
        std::fs::read_to_string(path)
    };

    text.map_err(|error| {
        let message = format!("{}: {error}", path.display());
        let problem = Problem::new(ProblemCode::FileAccess, message);
        Failure::new(ExitStatus::FileFailed, vec![problem])
    })
}

/// Without the end of the line, which most programs add to a text file.
fn read_password(path: &Path) -> Result<String, Failure> {
    let whole = read_text(path)?;
    // Some programs put a byte order mark before the text.
    let text = whole.strip_prefix('\u{feff}').unwrap_or(&whole);
    let line = text.strip_suffix('\n').unwrap_or(text);
    Ok(line.strip_suffix('\r').unwrap_or(line).to_owned())
}

fn read_edits(path: &Path) -> Result<Vec<Edit>, Failure> {
    let list = read_text(path)?;
    edits_from_json(&list).map_err(|problems| Failure::new(ExitStatus::WrongArguments, problems))
}

/// The file keeps formats, the places of cells, objects, sheets and settings as they are, so an
/// edit of these can't be saved.
fn not_saved_yet(edit: &Edit) -> Option<Problem> {
    let (action, target) = match edit {
        Edit::CopyCells { target, parts, .. } if takes_results(parts.as_ref()) => {
            ("copyCells with values", Some(target))
        }
        Edit::FillCells { target, parts, .. } if takes_results(parts.as_ref()) => {
            ("fillCells with values", Some(target))
        }
        Edit::WriteCells {
            target,
            styles: Some(_),
            ..
        } => ("writeCells with styles", Some(target)),
        Edit::SetCellStyle { target, .. } => ("setCellStyle", Some(target)),
        Edit::CopyCells { target, parts, .. } if takes_formats(parts.as_ref()) => {
            ("copyCells with formats", Some(target))
        }
        Edit::FillCells { target, parts, .. } if takes_formats(parts.as_ref()) => {
            ("fillCells with formats", Some(target))
        }
        Edit::ClearCells {
            target,
            parts: Some(parts),
        } if parts.has(ClearedPart::Styles) => ("clearCells with formats", Some(target)),
        Edit::InsertCells { target, .. } => ("insertCells", Some(target)),
        Edit::DeleteCells { target, .. } => ("deleteCells", Some(target)),
        Edit::MoveCells { source, .. } => ("moveCells", Some(source)),
        Edit::SortRows { target, .. } => ("sortRows", Some(target)),
        Edit::MergeCells { target } => ("mergeCells", Some(target)),
        Edit::CreateTable { target, .. } => ("createTable", Some(target)),
        Edit::ResizeTable { target, .. } => ("resizeTable", Some(target)),
        Edit::SetRowLayout { target, .. } => ("setRowLayout", Some(target)),
        Edit::SetColumnLayout { target, .. } => ("setColumnLayout", Some(target)),
        Edit::AddSheet(_) => ("addSheet", None),
        Edit::UpdateSheetSettings { .. } => ("updateSheetSettings", None),
        Edit::RemoveSheet { .. } => ("removeSheet", None),
        Edit::UpdateWorkbookSettings(_) => ("updateWorkbookSettings", None),
        Edit::SetObject(_) => ("setObject", None),
        Edit::RemoveObject(_) => ("removeObject", None),
        Edit::SetQueryResult(_) => ("setQueryResult", None),
        Edit::TableToCells { .. } => ("tableToCells", None),
        Edit::SetTableRows { .. } => ("setTableRows", None),
        Edit::WriteCells { .. }
        | Edit::EnterText { .. }
        | Edit::CopyCells { .. }
        | Edit::FillCells { .. }
        | Edit::ClearCells { .. } => return None,
    };

    let message = format!("The edit {action} can't be saved to a file yet.");
    let problem = Problem::new(ProblemCode::EditNotSupported, message)
        .with_hint("Only the content of cells can be changed here.");
    Some(match target {
        Some(cells) => problem.at(cells.clone()),
        None => problem,
    })
}

/// Such a copy writes what the engine calculates in place of a formula. It would be saved as fixed
/// content, also where the engine can't calculate the formula or gets another result than Excel.
fn takes_results(parts: Option<&CopiedParts>) -> bool {
    parts.is_some_and(|taken| taken.content == Some(CopiedContent::Values))
}

fn takes_formats(parts: Option<&CopiedParts>) -> bool {
    parts.is_none_or(|taken| taken.styles.is_some())
}

/// Such as a typed 5%, which gives its cell a format.
fn more_than_content() -> Problem {
    let message =
        "An edit changes more than the content of cells, which can't be saved to a file yet.";
    Problem::new(ProblemCode::EditNotSupported, message)
        .with_hint("Write the plain value with writeCells.")
}

/// What the engine would refuse if the file's reader told it: a write into a pivot table, and into
/// a part of an array entered with Ctrl+Shift+Enter. Excel changes all of such an array, or none.
fn fixed_cells(workbook: &WorkbookFile, changed: &[SheetArea]) -> Vec<Problem> {
    let sheets = workbook.sheets.iter().enumerate();
    let fixed = sheets.filter_map(|(index, sheet)| {
        let id = id_of_sheet(index);
        let on_sheet = changed.iter().filter(|cells| cells.sheet_id.as_str() == id);
        let areas: Vec<_> = on_sheet.map(|cells| cells.area).collect();

        let mut pivots = sheet.pivot_areas.areas.iter();
        let is_hit = |pivot: &&Area| areas.iter().any(|area| area.intersects(**pivot));
        if let Some(&pivot) = pivots.find(is_hit) {
            let cells = A1Reference::new(Some(&sheet.name), pivot);
            let message = format!("{cells} shows a pivot table.");
            return Some(Problem::new(ProblemCode::PivotOutput, message).at(cells));
        }

        let array = A1Reference::new(Some(&sheet.name), sheet.split_array(&areas)?);
        let message = format!("One formula fills all of {array}.");
        let problem = Problem::new(ProblemCode::SplitsSpill, message).at(array);
        Some(problem.with_hint("Clear the cell that holds the formula."))
    });
    fixed.collect()
}

/// When there are too many to read, errors stay before the others.
fn listed(mut problems: Vec<Problem>) -> ProblemList {
    let omitted_problem_count = problems.len().saturating_sub(PROBLEMS_LISTED_MAX);
    if omitted_problem_count > 0 {
        problems.sort_by_key(|problem| problem.severity != ProblemSeverity::Error);
        problems.truncate(PROBLEMS_LISTED_MAX);
    }

    ProblemList {
        problems,
        omitted_problem_count,
    }
}

/// A table keeps the names of its columns outside the cells too. Excel repairs a workbook in which
/// the two differ.
fn changed_headers(workbook: &WorkbookFile) -> Vec<Problem> {
    let of_sheets = workbook.sheets.iter().filter_map(|sheet| {
        let is_header = |at: &CellPos| sheet.table_headers.iter().any(|row| row.contains(*at));
        let mut changed = sheet.changed_cells().map(|(at, _)| at);
        let found = changed.find(is_header);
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

/// A cell without a format of its own is locked by that of its row, which the workbook doesn't know
/// yet. This is the only lock that it can't judge itself. It closes a sheet and never opens one, and
/// it goes as soon as the workbook has formats of rows.
fn unknown_locks(workbook: &WorkbookFile) -> Vec<Problem> {
    let sheets = workbook.sheets.iter();
    let unknown = sheets.filter(|sheet| {
        let is_unknown = sheet.protection.is_some() && !sheet.row_formats.is_empty();
        is_unknown && sheet.changed_cells().next().is_some()
    });
    unknown
        .map(|sheet| {
            let message = format!(
                "The sheet {} is protected, and its rows have formats that can lock cells.",
                sheet.name
            );
            let problem = Problem::new(ProblemCode::ProtectedSheet, message);
            problem.with_hint(UNLOCK_HINT)
        })
        .collect()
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
        if sheet.pivot_areas.has_unread {
            let message = format!(
                "A pivot table on the sheet {} can't be read. The edits can have changed its cells.",
                sheet.name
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

/// Without the cells of a written block that hold the same as before. A cell that a formula filled
/// has changed when it holds a value of its own now, or nothing.
fn written_cells<'a>(
    workbook: &'a WorkbookFile,
    calculation: &'a Calculation<'_>,
) -> impl Iterator<Item = WrittenCell> + 'a {
    let sheets = workbook.sheets.iter().enumerate();
    sheets.flat_map(move |(sheet_index, sheet)| {
        let changed = sheet.changed_cells().filter_map(|(at, cell)| {
            let after = CellContent::input_of(cell);
            let before = CellContent::input_of(sheet.shown_in_file(at));
            let own = CellContent::input_of(sheet.cell_in_file(at));
            (before != after || own != after).then_some((at, before, after))
        });
        let emptied = emptied_cells(sheet, sheet_index, &calculation.spills)
            .into_iter()
            .map(|(at, value)| (at, CellContent::input_of(value), CellContent::Blank));

        changed
            .chain(emptied)
            .map(|(at, before, after)| WrittenCell {
                cell: sheet.location_of(at).to_string(),
                before,
                after,
            })
    })
}

/// The cells that a replaced formula filled and that no formula fills now, with what they held.
fn emptied_cells<'a>(
    sheet: &'a FileSheet,
    sheet_index: usize,
    spills: &[Spill],
) -> BTreeMap<CellPos, BlockCell<'a>> {
    let mut left: BTreeMap<_, _> = sheet.cells_left_by_formulas().collect();
    if left.is_empty() {
        return left;
    }

    let on_sheet = spills
        .iter()
        .filter(|spill| spill.sheet_index == sheet_index);
    for (at, _) in on_sheet.flat_map(|spill| &spill.results) {
        left.remove(at);
    }
    left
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
        self.problems.write_text(output)?;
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
