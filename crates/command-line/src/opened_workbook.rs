//! The file as a workbook of the engine that can be edited, with the locks of its cells: a cell is
//! locked by its format, and the lock counts while its sheet is protected.

use std::hash::BuildHasher;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::{
    change_problem, ChangeRefusal, ColumnPatch, DocumentChanges, LineRuns, Opening, PasswordCheck,
    PasswordCheckFault, PasswordStep, Problem, ProblemCode, SettingsChange, SheetId,
};
use sheetwrite_engine::{OpeningWorkbook, Workbook};

use crate::calculation::{store_with_formats, Start};
use crate::cell_formats::column_formats;
use crate::report::{ExitStatus, Failure};
use crate::sheet_size::SheetRoom;
use crate::workbook_file::{id_of_sheet, FileSheet, FormatNumber, WorkbookFile};

/// More than any password needs at once; the check goes on until it is done.
const ROUNDS_AT_ONCE: u32 = 1_000_000;

/// `rooms` has one entry for each sheet.
///
/// # Errors
///
/// Why the engine can't hold the workbook.
pub(crate) fn open(
    workbook: &WorkbookFile,
    rooms: &[SheetRoom],
    start: &Start,
) -> Result<Workbook, Vec<Problem>> {
    let opening = OpeningWorkbook::new(store_with_formats(workbook, rooms, start)?);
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
        .map(|opened| opened.finish(new_opening()))
        .map_err(|refusal| vec![change_problem(ChangeRefusal::Document(refusal))])
}

/// The seed of the calculation is no help here: the same one gives the same numbers again.
#[expect(
    clippy::disallowed_types,
    reason = "its random start is what is wanted here, not a fast hash"
)]
fn new_opening() -> Opening {
    Opening::new(std::hash::RandomState::new().hash_one(()))
}

fn settings_of(workbook: &WorkbookFile, sheet: &FileSheet) -> Option<Vec<SettingsChange>> {
    let format = |number: FormatNumber| workbook.formats.get(usize_from_u32(number)).cloned();
    let runs = column_formats(workbook, sheet).into_iter();
    let patches = runs.filter_map(|(columns, number)| {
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

/// Leaves out the protection of these sheets. The file itself keeps it.
///
/// # Errors
///
/// When a sheet doesn't exist, or its password isn't given, isn't right or can't be checked.
pub(crate) fn unlock(
    workbook: &mut WorkbookFile,
    names: &[String],
    password: Option<&str>,
) -> Result<(), Failure> {
    for name in names {
        let place = workbook
            .place_of_sheet(name)
            .map_err(|problem| Failure::new(ExitStatus::WrongArguments, vec![problem]))?;
        let sheet = &mut workbook.sheets[place];
        let protection = sheet.protection.as_ref();
        if let Some(stored) = protection.and_then(|own| own.password.as_ref()) {
            check_password(&sheet.name, stored, password)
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
