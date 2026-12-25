use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::JsonKind;

use crate::address::A1Reference;
use crate::edits::cell_input::{name_of, CellInputs};
use crate::edits::link_plan::GivenLinkedSheet;
use crate::edits::result::Problems;
use crate::ids::ObjectId;
use crate::line_settings::{HeightInPixels, HeightSource, RowHeight, RowPatch};
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::{
    checked_list, choice, entries_from_json, whole_number, Choice, Fields, Input, RecordError,
};
use crate::style::{place_in_style, Style};

choice! {
    EditAction {
        WriteCells = "writeCells",
        ClearCells = "clearCells",
        EnterText = "enterText",
        SetCellStyle = "setCellStyle",
        MergeCells = "mergeCells",
        InsertCells = "insertCells",
        DeleteCells = "deleteCells",
        MoveCells = "moveCells",
        SortRows = "sortRows",
        SetColumnLayout = "setColumnLayout",
        SetRowLayout = "setRowLayout",
        SetObject = "setObject",
        RemoveObject = "removeObject",
        SetLinkedValues = "setLinkedValues",
        AddSheet = "addSheet",
        UpdateSheetSettings = "updateSheetSettings",
        RemoveSheet = "removeSheet",
        UpdateWorkbookSettings = "updateWorkbookSettings",
    }
}

choice! {
    ClearedPart {
        Content = "content",
        Styles = "styles",
    }
}

checked_list! {
    ClearedParts of ClearedPart, up to 2
}

impl ClearedParts {
    pub(super) fn has(&self, part: ClearedPart) -> bool {
        self.0.contains(&part)
    }
}

/// An object that is new or changes. Without a sheet, it belongs to the workbook.
#[derive(Clone, Debug)]
pub struct GivenObject {
    pub(super) sheet_name: Option<String>,
    pub(super) object_type: ObjectType,
    /// `None` makes a new object.
    pub(super) id: Option<ObjectId>,
    /// A JSON object: all fields of a new object, or only those that change.
    pub(super) fields: Box<str>,
}

#[derive(Clone, Debug)]
pub struct NamedObject {
    pub(super) sheet_name: Option<String>,
    pub(super) object_type: ObjectType,
    pub(super) id: ObjectId,
}

#[derive(Clone, Debug)]
pub enum Edit {
    /// A target of one cell is the first cell of a block.
    WriteCells {
        target: A1Reference,
        values: CellInputs,
    },
    /// Reads the text as if someone typed it in each of the cells. A formula is
    /// written for the first one.
    EnterText {
        target: A1Reference,
        text: String,
    },
    /// Changes only what the style names. The rest stays as each cell shows it.
    SetCellStyle {
        target: A1Reference,
        style: Box<Style>,
    },
    ClearCells {
        target: A1Reference,
        /// Only the content without it, as Excel's Delete key does.
        parts: Option<ClearedParts>,
    },
    /// The target is whole rows.
    SetRowLayout {
        target: A1Reference,
        patch: RowPatch,
    },
    UpdateSheetSettings {
        sheet_name: String,
        settings: SheetSettingsUpdate,
    },
    /// Leaves the first content of the area, in its first cell.
    MergeCells {
        target: A1Reference,
    },
    SetObject(GivenObject),
    RemoveObject(NamedObject),
    /// Everything that is known of a linked workbook's cells.
    SetLinkedValues {
        id: ObjectId,
        sheets: Vec<GivenLinkedSheet>,
    },
    /// Planning refuses it by its name.
    NotSupported(EditAction),
}

whole_number! {
    RowsToFreeze(u32), 0..=1_048_575
}

whole_number! {
    ColumnsToFreeze(u32), 0..=16_383
}

/// `None` leaves a setting as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct SheetSettingsUpdate {
    pub frozen_rows: Option<RowsToFreeze>,
    pub frozen_columns: Option<ColumnsToFreeze>,
}

impl SheetSettingsUpdate {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let (rows, columns) = ("frozenRowCount", "frozenColumnCount");
        let fields = Fields::open(input, &[rows, columns]);
        Self {
            frozen_rows: fields.has(rows).then(|| fields.field(rows)),
            frozen_columns: fields.has(columns).then(|| fields.field(columns)),
        }
    }
}

/// `heightInPixels` is `null` for a row that is to fit its text again.
fn row_patch(fields: &Fields<'_, '_>) -> RowPatch {
    let (height, hidden) = ("heightInPixels", "hidden");
    let new_height = || {
        let pixels: Option<HeightInPixels> = fields.field(height);
        pixels.map(|given| RowHeight {
            points: given.into(),
            source: HeightSource::Set,
        })
    };

    RowPatch {
        height: fields.has(height).then(new_height),
        is_hidden: fields.has(hidden).then(|| fields.field(hidden)),
        ..RowPatch::default()
    }
}

const ACTION_CHARACTERS_MAX: usize = 64;

/// Why an entry of the list is no edit.
enum UnknownAction {
    /// What stands there, with its article.
    NoEdit(&'static str),
    None,
    Word(String),
}

impl Edit {
    pub const COUNT_MAX: usize = 10_000;

    #[expect(
        clippy::too_many_lines,
        reason = "one table with the fields of each edit"
    )]
    fn read(input: &mut Input<'_, '_>) -> Result<Self, UnknownAction> {
        if input.kind() != Some(JsonKind::Object) {
            return Err(UnknownAction::NoEdit(name_of(input.kind())));
        }

        let word = input.text_of_member("action").ok_or(UnknownAction::None)?;
        let action = EditAction::from_word(&word).ok_or_else(|| {
            let shown = word.chars().take(ACTION_CHARACTERS_MAX).collect();
            UnknownAction::Word(shown)
        })?;

        Ok(match action {
            EditAction::WriteCells => {
                let fields = Fields::open(input, &["action", "target", "values"]);
                Self::WriteCells {
                    target: fields.field("target"),
                    values: fields.read("values", CellInputs::read),
                }
            }
            EditAction::ClearCells => {
                let fields = Fields::open(input, &["action", "target", "parts"]);
                Self::ClearCells {
                    target: fields.field("target"),
                    parts: fields.field("parts"),
                }
            }
            EditAction::EnterText => {
                let fields = Fields::open(input, &["action", "target", "text"]);
                Self::EnterText {
                    target: fields.field("target"),
                    text: fields.field("text"),
                }
            }
            EditAction::SetCellStyle => {
                let fields = Fields::open(input, &["action", "target", "style"]);
                Self::SetCellStyle {
                    target: fields.field("target"),
                    style: fields.field("style"),
                }
            }
            EditAction::SetRowLayout => {
                let names = ["action", "target", "heightInPixels", "hidden"];
                let fields = Fields::open(input, &names);
                Self::SetRowLayout {
                    target: fields.field("target"),
                    patch: row_patch(&fields),
                }
            }
            EditAction::UpdateSheetSettings => {
                let fields = Fields::open(input, &["action", "sheetName", "settings"]);
                Self::UpdateSheetSettings {
                    sheet_name: fields.field("sheetName"),
                    settings: fields.read("settings", SheetSettingsUpdate::read),
                }
            }
            EditAction::MergeCells => {
                let fields = Fields::open(input, &["action", "target"]);
                Self::MergeCells {
                    target: fields.field("target"),
                }
            }
            EditAction::SetObject => {
                let fields = Fields::open(input, &["action", "sheetName", "type", "id", "object"]);
                Self::SetObject(GivenObject {
                    sheet_name: fields.field("sheetName"),
                    object_type: fields.field("type"),
                    id: fields.field("id"),
                    fields: fields.read("object", |object| object.raw_object()),
                })
            }
            EditAction::SetLinkedValues => {
                let fields = Fields::open(input, &["action", "id", "sheets"]);
                let mut sheets = Vec::new();
                fields.read("sheets", |list| {
                    list.each_entry(usize::MAX, |sheet| {
                        sheets.push(GivenLinkedSheet::read(sheet));
                    });
                });
                Self::SetLinkedValues {
                    id: fields.field("id"),
                    sheets,
                }
            }
            EditAction::RemoveObject => {
                let fields = Fields::open(input, &["action", "sheetName", "type", "id"]);
                Self::RemoveObject(NamedObject {
                    sheet_name: fields.field("sheetName"),
                    object_type: fields.field("type"),
                    id: fields.field("id"),
                })
            }
            EditAction::InsertCells
            | EditAction::DeleteCells
            | EditAction::MoveCells
            | EditAction::SortRows
            | EditAction::SetColumnLayout
            | EditAction::AddSheet
            | EditAction::RemoveSheet
            | EditAction::UpdateWorkbookSettings => Self::NotSupported(action),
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
        .map_err(|error| Problems::first_of(vec![unreadable("edits", &error)]))?;

    let mut edits = Vec::with_capacity(entries.len());
    let mut problems = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let place = format!("edits[{index}]");
        let problem = match entry {
            Ok(Ok(edit)) => {
                edits.push(edit);
                continue;
            }
            Ok(Err(unknown)) => unknown_edit(&place, &unknown),
            Err(error) => unreadable(&place, &error),
        };
        problems.push(problem.in_edit(u32_from_usize(index)));
    }

    if problems.is_empty() {
        Ok(edits)
    } else {
        Err(Problems::first_of(problems))
    }
}

fn unknown_edit(place: &str, unknown: &UnknownAction) -> Problem {
    let message = match unknown {
        UnknownAction::NoEdit(given) => format!("{place} is {given}, not an edit."),
        UnknownAction::None => format!("{place} has no action."),
        UnknownAction::Word(word) => format!("{place}.action is \"{word}\", which doesn't exist."),
    };

    Problem::new(ProblemCode::UnknownEdit, message)
}

/// `place` is that of the edit, or of the list.
pub(super) fn unreadable(place: &str, error: &RecordError) -> Problem {
    let invalid = |message: String| Problem::new(ProblemCode::InvalidEdit, message);
    let at = |field: &str| {
        let separator = if field.is_empty() { "" } else { "." };
        format!("{place}{separator}{field}")
    };

    match error {
        RecordError::NotJson => invalid("The text is not JSON.".to_owned()),
        RecordError::NotLoaded => invalid(format!("{place} needs code that isn't loaded yet.")),
        RecordError::MissingField(field) => invalid(format!("{} is missing.", at(field))),
        RecordError::InvalidField(field) if field.is_empty() => invalid(format!(
            "{place} is not a list, such as [{{\"action\": …}}]."
        )),
        RecordError::InvalidField(field) => invalid(format!(
            "{} has a value that isn't allowed there, or is there twice.",
            at(field)
        )),
        RecordError::Explained { field, reason } => invalid(format!("{} {reason}.", at(field))),
        RecordError::InvalidAddress {
            field,
            error: reason,
        } => Problem::new(
            ProblemCode::InvalidAddress,
            format!("{}: {reason}", at(field)),
        )
        .with_hint(reason.hint()),
        RecordError::TooManyEntries { field, count_max } => {
            invalid(format!("{} has more than {count_max} entries.", at(field)))
        }
        RecordError::UnknownField { field, known } => {
            let name = field.rsplit('.').next().unwrap_or(field);
            let in_style = place_in_style(name).filter(|_| known.contains(&"font"));
            let hint = in_style.map_or_else(
                || format!("The fields there are {}.", known.join(", ")),
                |place| format!("In a style, it is {place}."),
            );
            Problem::new(
                ProblemCode::UnknownField,
                format!("{} doesn't exist.", at(field)),
            )
            .with_hint(hint)
        }
    }
}

#[cfg(test)]
mod tests;
