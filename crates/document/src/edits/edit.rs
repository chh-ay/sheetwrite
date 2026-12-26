use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::JsonKind;

use crate::address::A1Reference;
use crate::column_width::WidthInPixels;
use crate::edits::cell_input::{name_of, CellInputs};
use crate::edits::link_plan::GivenLinkedSheet;
use crate::edits::result::Problems;
use crate::ids::ObjectId;
use crate::line_settings::{ColumnPatch, HeightInPixels, HeightSource, RowHeight, RowPatch};
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::{
    checked_list, choice, entries_from_json, whole_number, Choice, Fields, Input, Record,
    RecordError,
};
use crate::sort_keys::SortKeys;
use crate::style::{place_in_style, Color, Style};
use crate::tabs::{SheetKind, SheetVisibility};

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
        BreakLinks = "breakLinks",
        AddSheet = "addSheet",
        UpdateSheetSettings = "updateSheetSettings",
        RemoveSheet = "removeSheet",
        UpdateWorkbookSettings = "updateWorkbookSettings",
    }
}

choice! {
    ClearedPart {
        Content = "content",
        /// Conditional formats too.
        Styles = "styles",
        Notes = "notes",
        Links = "links",
        ValidationRules = "validationRules",
    }
}

checked_list! {
    ClearedParts of ClearedPart, up to 5
}

impl ClearedParts {
    pub(super) fn has(&self, part: ClearedPart) -> bool {
        self.0.contains(&part)
    }
}

choice! {
    /// Where the cells after inserted ones go.
    InsertShift {
        Down = "down",
        Right = "right",
    }
}

choice! {
    /// Where the cells after deleted ones go.
    DeleteShift {
        Up = "up",
        Left = "left",
    }
}

choice! {
    DestinationMode {
        /// Overwrites the cells there, as Excel's Cut and Paste does.
        Replace = "replace",
        /// Makes room for whole rows or columns, as Excel's Insert Cut Cells does.
        Insert = "insert",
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
        /// Only the content without it, as Excel's Delete key does. Links go with it.
        parts: Option<ClearedParts>,
    },
    /// Leaves the first content of the area, in its first cell.
    MergeCells {
        target: A1Reference,
    },
    /// The target is whole rows.
    SetRowLayout {
        target: A1Reference,
        patch: RowPatch,
    },
    /// The target is whole columns.
    SetColumnLayout {
        target: A1Reference,
        width: Option<NewWidth>,
        /// The rest of what changes.
        patch: ColumnPatch,
    },
    AddSheet(NewSheet),
    RemoveSheet {
        sheet_name: String,
    },
    UpdateSheetSettings {
        sheet_name: String,
        /// The new name.
        name: Option<String>,
        settings: SheetSettingsUpdate,
    },
    SetObject(GivenObject),
    RemoveObject(NamedObject),
    /// Everything that is known of a linked workbook's cells.
    SetLinkedValues {
        id: ObjectId,
        sheets: Vec<GivenLinkedSheet>,
    },
    /// Each formula that reads one of these linked workbooks becomes what it shows.
    BreakLinks {
        ids: Vec<ObjectId>,
    },
    /// Whole rows and columns need no `shift`.
    InsertCells {
        target: A1Reference,
        shift: Option<InsertShift>,
    },
    DeleteCells {
        target: A1Reference,
        shift: Option<DeleteShift>,
    },
    MoveCells {
        source: A1Reference,
        start_cell: A1Reference,
        /// [`DestinationMode::Replace`] without it.
        destination_mode: Option<DestinationMode>,
    },
    /// Moves the cells of each row together. Whole columns end where the sheet does.
    SortRows {
        target: A1Reference,
        keys: SortKeys,
        has_header_row: Option<bool>,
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

whole_number! {
    /// Where a tab stands among all tabs, hidden ones too, counted from 0.
    TabIndex(u32), 0..=9_999
}

#[derive(Clone, Debug)]
pub struct NewSheet {
    pub name: String,
    pub kind: SheetKind,
    /// Without a place, it becomes the last tab.
    pub settings: SheetSettingsUpdate,
}

#[derive(Clone, Copy, Debug)]
pub enum TabColor {
    Own(Color),
    /// `null` in JSON.
    None,
}

impl TabColor {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let color: Option<Color> = Record::read(input);
        color.map_or(Self::None, Self::Own)
    }

    pub(super) const fn color(self) -> Option<Color> {
        match self {
            Self::Own(color) => Some(color),
            Self::None => None,
        }
    }
}

/// `None` leaves a setting as it is, or gives a new sheet the usual one.
#[derive(Clone, Copy, Debug, Default)]
pub struct SheetSettingsUpdate {
    pub tab_index: Option<TabIndex>,
    pub visibility: Option<SheetVisibility>,
    pub color: Option<TabColor>,
    pub frozen_rows: Option<RowsToFreeze>,
    pub frozen_columns: Option<ColumnsToFreeze>,
}

impl SheetSettingsUpdate {
    const NAMES: [&str; 5] = [
        "tabIndex",
        "visibility",
        "tabColor",
        "frozenRowCount",
        "frozenColumnCount",
    ];

    fn of_new_sheet(input: &mut Input<'_, '_>) -> Self {
        Self::from_fields(&Fields::open(input, &Self::NAMES))
    }

    /// With the sheet's new name, which a new sheet has beside its settings.
    fn with_name(input: &mut Input<'_, '_>) -> (Option<String>, Self) {
        let [index, visibility, color, rows, columns] = Self::NAMES;
        let fields = Fields::open(input, &["name", index, visibility, color, rows, columns]);
        (given(&fields, "name"), Self::from_fields(&fields))
    }

    fn from_fields(fields: &Fields<'_, '_>) -> Self {
        let [index, visibility, color, rows, columns] = Self::NAMES;
        Self {
            tab_index: given(fields, index),
            visibility: given(fields, visibility),
            color: fields
                .has(color)
                .then(|| fields.read(color, TabColor::read)),
            frozen_rows: given(fields, rows),
            frozen_columns: given(fields, columns),
        }
    }
}

fn given<T: Record>(fields: &Fields<'_, '_>, name: &'static str) -> Option<T> {
    fields.has(name).then(|| fields.field(name))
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

/// Only the workbook knows how many digits of its font that is.
#[derive(Clone, Copy, Debug)]
pub enum NewWidth {
    /// `null` in JSON: as wide as the sheet's other columns.
    Usual,
    Pixels(WidthInPixels),
}

impl NewWidth {
    fn from_fields(fields: &Fields<'_, '_>) -> Option<Self> {
        let width = "widthInPixels";
        fields.has(width).then(|| {
            let pixels: Option<WidthInPixels> = fields.field(width);
            pixels.map_or(Self::Usual, Self::Pixels)
        })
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
        reason = "one short arm for each kind of edit, best read as one list"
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
            EditAction::MergeCells => {
                let fields = Fields::open(input, &["action", "target"]);
                Self::MergeCells {
                    target: fields.field("target"),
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
            EditAction::SetColumnLayout => {
                let names = [
                    "action",
                    "target",
                    "widthInPixels",
                    "hidden",
                    "numberLocale",
                ];
                let fields = Fields::open(input, &names);
                Self::SetColumnLayout {
                    target: fields.field("target"),
                    width: NewWidth::from_fields(&fields),
                    patch: ColumnPatch {
                        is_hidden: given(&fields, "hidden"),
                        number_locale: given(&fields, "numberLocale"),
                        ..ColumnPatch::default()
                    },
                }
            }
            EditAction::AddSheet => {
                let fields = Fields::open(input, &["action", "sheetName", "kind", "settings"]);
                let read_settings = || fields.read("settings", SheetSettingsUpdate::of_new_sheet);
                Self::AddSheet(NewSheet {
                    name: fields.field("sheetName"),
                    kind: given(&fields, "kind").unwrap_or_default(),
                    settings: if fields.has("settings") {
                        read_settings()
                    } else {
                        SheetSettingsUpdate::default()
                    },
                })
            }
            EditAction::RemoveSheet => {
                let fields = Fields::open(input, &["action", "sheetName"]);
                Self::RemoveSheet {
                    sheet_name: fields.field("sheetName"),
                }
            }
            EditAction::UpdateSheetSettings => {
                let fields = Fields::open(input, &["action", "sheetName", "settings"]);
                let (name, settings) = fields.read("settings", SheetSettingsUpdate::with_name);
                Self::UpdateSheetSettings {
                    sheet_name: fields.field("sheetName"),
                    name,
                    settings,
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
            EditAction::BreakLinks => {
                let fields = Fields::open(input, &["action", "ids"]);
                Self::BreakLinks {
                    ids: fields.read("ids", |list| list.list(Self::COUNT_MAX)),
                }
            }
            EditAction::SetLinkedValues => {
                let fields = Fields::open(input, &["action", "id", "sheets"]);
                Self::SetLinkedValues {
                    id: fields.field("id"),
                    sheets: fields.read("sheets", GivenLinkedSheet::read_all),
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
            EditAction::InsertCells => {
                let fields = Fields::open(input, &["action", "target", "shift"]);
                Self::InsertCells {
                    target: fields.field("target"),
                    shift: fields.field("shift"),
                }
            }
            EditAction::DeleteCells => {
                let fields = Fields::open(input, &["action", "target", "shift"]);
                Self::DeleteCells {
                    target: fields.field("target"),
                    shift: fields.field("shift"),
                }
            }
            EditAction::MoveCells => {
                let known = ["action", "source", "startCell", "destinationMode"];
                let fields = Fields::open(input, &known);
                Self::MoveCells {
                    source: fields.field("source"),
                    start_cell: fields.field("startCell"),
                    destination_mode: fields.field("destinationMode"),
                }
            }
            EditAction::SortRows => {
                let known = ["action", "target", "keys", "hasHeaderRow"];
                let fields = Fields::open(input, &known);
                Self::SortRows {
                    target: fields.field("target"),
                    keys: fields.field("keys"),
                    has_header_row: fields.field("hasHeaderRow"),
                }
            }
            EditAction::UpdateWorkbookSettings => Self::NotSupported(action),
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
