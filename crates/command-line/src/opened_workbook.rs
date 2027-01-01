//! The file as a workbook of the engine that can be edited, with the locks of its cells: a cell is
//! locked by its format, and the lock counts while its sheet is protected.

use std::path::Path;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{
    change_problem, ChangeRefusal, ColumnPatch, DocumentChanges, LineRuns, PasswordCheck,
    PasswordCheckFault, PasswordStep, Problem, ProblemCode, SettingsChange, SheetId,
};
use sheetwrite_engine::{OpeningWorkbook, Workbook};

use crate::arguments::EditArguments;
use crate::calculation::{store_with_formats, Start};
use crate::edit::read_text;
use crate::report::{ExitStatus, Failure};
use crate::workbook_file::{id_of_sheet, FileSheet, FormatNumber, WorkbookFile};

/// More than any password needs at once; the check goes on until it is done.
const ROUNDS_AT_ONCE: u32 = 1_000_000;

/// # Errors
///
/// Why the engine can't hold the workbook.
pub(crate) fn open(workbook: &WorkbookFile, start: &Start) -> Result<Workbook, Vec<Problem>> {
    let opening = OpeningWorkbook::new(store_with_formats(workbook, start)?);
    let mut settings = Vec::new();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        // Without them the sheet would be open.
        let (Some(id), Some(own)) = (
            SheetId::new(&id_of_sheet(index)),
            settings_of(workbook, sheet),
        ) else {
            let message = format!("The locks of the sheet {} can't be read.", sheet.name);
            return Err(vec![Problem::new(ProblemCode::ProtectedSheet, message)]);
        };
        settings.extend(own.into_iter().map(|one| (id.clone(), one)));
    }

    let document = DocumentChanges {
        settings,
        ..DocumentChanges::default()
    };
    opening
        .with_document(document)
        .map(OpeningWorkbook::finish)
        .map_err(|refusal| vec![change_problem(ChangeRefusal::Document(refusal))])
}

fn settings_of(workbook: &WorkbookFile, sheet: &FileSheet) -> Option<Vec<SettingsChange>> {
    let format = |number: FormatNumber| workbook.formats.get(usize_from_u32(number)).cloned();
    let columns = runs_of(&sheet.column_formats).into_iter();
    let patches = columns.filter_map(|(columns, number)| {
        let patch = ColumnPatch {
            format: Some(Some(Box::new(format(number)?))),
            ..ColumnPatch::default()
        };
        Some((columns, patch))
    });

    let mut settings = vec![SettingsChange::Columns(LineRuns::new(patches)?)];
    if let Some(own) = &sheet.protection {
        settings.push(SettingsChange::Protection(Some(Box::new(own.clone()))));
    }
    Some(settings)
}

/// Where the runs of a file overlap, the later one counts.
fn runs_of(columns: &[(Lines, FormatNumber)]) -> Vec<(Lines, FormatNumber)> {
    let last = columns.iter().map(|(run, _)| run.last()).max();
    let mut formats = vec![0; last.map_or(0, |column| usize_from_u32(column) + 1)];
    for (run, format) in columns {
        formats[usize_from_u32(run.first())..=usize_from_u32(run.last())].fill(*format);
    }

    let mut first = 0;
    let alike = formats.chunk_by(|one, next| one == next);
    alike
        .filter_map(|run| {
            let count = u32_from_usize(run.len());
            let lines = Lines::new(Axis::Column, first, count)?;
            first += count;
            Some((lines, run[0]))
        })
        .filter(|(_, format)| *format != 0)
        .collect()
}

/// Leaves out the protection of the sheets that `--unlock` names. The file itself keeps it.
///
/// # Errors
///
/// When a sheet doesn't exist, or its password isn't given, isn't right or can't be checked.
pub(crate) fn unlock(workbook: &mut WorkbookFile, asked: &EditArguments) -> Result<(), Failure> {
    let password = asked.password_file.as_deref();
    let password = password.map(read_password).transpose()?;
    for name in &asked.unlock {
        let place = workbook
            .place_of_sheet(name)
            .map_err(|problem| Failure::new(ExitStatus::WrongArguments, vec![problem]))?;
        let sheet = &mut workbook.sheets[place];
        let stored = sheet
            .protection
            .as_ref()
            .and_then(|own| own.password.as_ref());
        if let Some(stored) = stored {
            check_password(&sheet.name, stored, password.as_deref())
                .map_err(|problem| Failure::new(ExitStatus::Refused, vec![problem]))?;
        }
        sheet.protection = None;
    }

    Ok(())
}

fn check_password(sheet: &str, stored: &PasswordCheck, typed: Option<&str>) -> Result<(), Problem> {
    let mut attempt = stored
        .attempt(typed.unwrap_or_default())
        .map_err(|fault| match fault {
            PasswordCheckFault::UnsupportedAlgorithm => Problem::new(
                ProblemCode::UnsupportedPassword,
                format!("The password of the sheet {sheet} can't be checked here."),
            ),
            PasswordCheckFault::Damaged => Problem::new(
                ProblemCode::DamagedPassword,
                format!("The password of the sheet {sheet} is damaged, so the sheet stays locked."),
            ),
        })?;
    if typed.is_none() {
        let message = format!("The sheet {sheet} has a password.");
        let needed = Problem::new(ProblemCode::PasswordNeeded, message);
        return Err(needed.with_hint("Give a file with the password to --password-file."));
    }

    loop {
        match attempt.advance(ROUNDS_AT_ONCE) {
            PasswordStep::Unfinished => {}
            PasswordStep::Right => return Ok(()),
            PasswordStep::Wrong => {
                let message = format!("This isn't the password of the sheet {sheet}.");
                return Err(Problem::new(ProblemCode::WrongPassword, message));
            }
        }
    }
}

/// Without the end of the line, which most programs add to a text file.
fn read_password(path: &Path) -> Result<String, Failure> {
    let text = read_text(path)?;
    let line = text.strip_suffix('\n').unwrap_or(&text);
    Ok(line.strip_suffix('\r').unwrap_or(line).to_owned())
}
