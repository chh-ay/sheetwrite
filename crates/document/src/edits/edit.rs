use sheetwrite_base::number_conversion::u32_from_usize;

use crate::address::A1Reference;
use crate::edits::cell_input::CellInputs;
use crate::edits::result::Problems;
use crate::problem::{Problem, ProblemCode};
use crate::record::{choice, entries_from_json, Choice, Fields, Input, RecordError};

choice! {
    EditAction {
        WriteCells = "writeCells",
        ClearCells = "clearCells",
        EnterText = "enterText",
        SetCellStyle = "setCellStyle",
        InsertCells = "insertCells",
        DeleteCells = "deleteCells",
        MoveCells = "moveCells",
        SortRows = "sortRows",
        SetColumnLayout = "setColumnLayout",
        SetRowLayout = "setRowLayout",
        SetSheetObject = "setSheetObject",
        RemoveSheetObject = "removeSheetObject",
        SetDefinedName = "setDefinedName",
        RemoveDefinedName = "removeDefinedName",
        AddSheet = "addSheet",
        UpdateSheetSettings = "updateSheetSettings",
        RemoveSheet = "removeSheet",
        UpdateWorkbookSettings = "updateWorkbookSettings",
    }
}

#[derive(Clone, Debug)]
pub enum Edit {
    /// A target of one cell is the first cell of a block.
    WriteCells {
        target: A1Reference,
        values: CellInputs,
    },
    /// Leaves styles, notes and everything else in place.
    ClearCells { target: A1Reference },
    /// Planning refuses it by its name.
    NotSupported(EditAction),
}

impl Edit {
    pub const COUNT_MAX: usize = 10_000;

    fn read(input: &mut Input<'_, '_>) -> Option<Self> {
        let word = input.text_of_member("action")?;

        Some(match EditAction::from_word(&word)? {
            EditAction::WriteCells => {
                let fields = Fields::open(input, &["action", "target", "values"]);
                Self::WriteCells {
                    target: fields.field("target"),
                    values: fields.read("values", CellInputs::read),
                }
            }
            EditAction::ClearCells => {
                let fields = Fields::open(input, &["action", "target"]);
                Self::ClearCells {
                    target: fields.field("target"),
                }
            }
            action @ (EditAction::EnterText
            | EditAction::SetCellStyle
            | EditAction::InsertCells
            | EditAction::DeleteCells
            | EditAction::MoveCells
            | EditAction::SortRows
            | EditAction::SetColumnLayout
            | EditAction::SetRowLayout
            | EditAction::SetSheetObject
            | EditAction::RemoveSheetObject
            | EditAction::SetDefinedName
            | EditAction::RemoveDefinedName
            | EditAction::AddSheet
            | EditAction::UpdateSheetSettings
            | EditAction::RemoveSheet
            | EditAction::UpdateWorkbookSettings) => Self::NotSupported(action),
        })
    }
}

/// Reads a list of edits.
///
/// # Errors
///
/// One problem for each edit that can't be read.
pub fn edits_from_json(text: &str) -> Result<Vec<Edit>, Problems> {
    let entries = entries_from_json(text, Edit::COUNT_MAX, Edit::read)
        .map_err(|error| Problems::first_of(vec![unreadable(&error)]))?;

    let mut edits = Vec::with_capacity(entries.len());
    let mut problems = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        match entry {
            Ok(Some(edit)) => edits.push(edit),
            Ok(None) => problems.push(unknown_edit().in_edit(u32_from_usize(index))),
            Err(error) => problems.push(unreadable(&error).in_edit(u32_from_usize(index))),
        }
    }

    if problems.is_empty() {
        Ok(edits)
    } else {
        Err(Problems::first_of(problems))
    }
}

fn unknown_edit() -> Problem {
    Problem::new(
        ProblemCode::UnknownEdit,
        "The edit has no action that exists.",
    )
}

fn unreadable(error: &RecordError) -> Problem {
    let invalid = |message: String| Problem::new(ProblemCode::InvalidEdit, message);

    match error {
        RecordError::NotJson => invalid("The text is not JSON.".to_owned()),
        RecordError::MissingField(field) => invalid(format!("The field {field} is missing.")),
        RecordError::InvalidField(field) if field.is_empty() => {
            invalid("The edits are not a list.".to_owned())
        }
        RecordError::InvalidField(field) => {
            invalid(format!("The field {field} holds a value it can't have."))
        }
        RecordError::InvalidAddress {
            field,
            error: reason,
        } => Problem::new(ProblemCode::InvalidAddress, format!("{field}: {reason}"))
            .with_hint(reason.hint()),
        RecordError::TooManyEntries { field, count_max } if field.is_empty() => {
            invalid(format!("The list has more than {count_max} edits."))
        }
        RecordError::TooManyEntries { field, count_max } => invalid(format!(
            "The field {field} has more than {count_max} entries."
        )),
        RecordError::UnknownField(field) => Problem::new(
            ProblemCode::UnknownField,
            format!("The edit has no field {field}."),
        ),
    }
}

#[cfg(test)]
mod tests;
