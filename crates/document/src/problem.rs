use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::ids::ObjectId;
use crate::object_type::ObjectType;
use crate::record::{checked_list, choice, record};

choice! {
    ProblemSeverity {
        Error = "error",
        Warning = "warning",
        Info = "info",
    }
}

choice! {
    /// A caller may act on the code: its meaning never changes.
    ProblemCode {
        FileAccess = "file-access",
        NotAWorkbook = "not-a-workbook",
        OldOrLockedWorkbook = "old-or-locked-workbook",
        DamagedFile = "damaged-file",
        InvalidWorkbook = "invalid-workbook",
        FileTooLarge = "file-too-large",
        TooLargeToSave = "too-large-to-save",
        InvalidAddress = "invalid-address",
        SheetNotFound = "sheet-not-found",
        TooManyCells = "too-many-cells",
        NotCalculated = "not-calculated",
        FormulaSyntax = "formula-syntax",
        UnknownName = "unknown-name",
        CellError = "cell-error",
        CircularReference = "circular-reference",
        SavedResultDiffers = "saved-result-differs",
        NoSavedResult = "no-saved-result",
        UnknownEdit = "unknown-edit",
        EditNotSupported = "edit-not-supported",
        InvalidEdit = "invalid-edit",
        UnknownField = "unknown-field",
        OutsideSheet = "outside-sheet",
        /// Nobody may change the cells without the permission of their protected range.
        Protected = "protected",
        /// The formula of a protected range locks the cells.
        Locked = "locked",
        PivotOutput = "pivot-output",
        SplitsSpill = "splits-spill",
        NotLoaded = "not-loaded",
        NoRoom = "no-room",
        NoChange = "no-change",
        NotChecked = "not-checked",
        FileExists = "file-exists",
        FileChanged = "file-changed",
        /// Someone else has edited since the revision that the caller expects.
        WorkbookChanged = "workbook-changed",
        /// The value was refused, or left out.
        Validation = "validation",
        /// The rule warns about the value and doesn't refuse it.
        ValidationAlert = "validation-alert",
        ObjectNotFound = "not-found",
        CellHasNote = "cell-has-note",
        CellHasSparkline = "cell-has-sparkline",
        OverlapsMerge = "overlaps-merge",
        TearsMerge = "tears-merge",
        OverlapsTable = "overlaps-table",
        TearsTable = "tears-table",
        RemovesTableHeader = "removes-table-header",
        RemovesTableRows = "removes-table-rows",
        TableDoesntFitItsArea = "table-doesnt-fit-its-area",
        FormulaTooLong = "formula-too-long",
        PartsCellsFromLock = "parts-cells-from-lock",
        TooManyAreas = "too-many-areas",
        TooManyObjects = "too-many-objects",
        NameTaken = "name-taken",
        RelatesTableToItself = "relates-table-to-itself",
        ColumnsAlreadyRelated = "columns-already-related",
        TablesAlreadyRelated = "tables-already-related",
        ClosesRelationshipCycle = "closes-relationship-cycle",
        OutputTableTaken = "output-table-taken",
        JoinsMissingQuery = "joins-missing-query",
        JoinsItself = "joins-itself",
        PivotHasProblem = "pivot-has-problem",
        PivotsReadDifferentSources = "pivots-read-different-sources",
        OverlapsDashboardItem = "overlaps-dashboard-item",
        WrongKindOfSheet = "wrong-kind-of-sheet",
        /// A dashboard has no cells, rows or columns.
        SheetWithoutCells = "sheet-without-cells",
        ImageNotFound = "image-not-found",
        /// A workbook shows at least one sheet.
        LastVisibleSheet = "last-visible-sheet",
        TooManySheets = "too-many-sheets",
        /// Formulas or names read it.
        LinkedWorkbookInUse = "linked-workbook-in-use",
    }
}

impl ProblemCode {
    #[must_use]
    pub const fn severity(self) -> ProblemSeverity {
        match self {
            Self::FileAccess
            | Self::NotAWorkbook
            | Self::OldOrLockedWorkbook
            | Self::DamagedFile
            | Self::InvalidWorkbook
            | Self::FileTooLarge
            | Self::TooLargeToSave
            | Self::InvalidAddress
            | Self::SheetNotFound
            | Self::TooManyCells
            | Self::NotCalculated
            | Self::FormulaSyntax
            | Self::UnknownName
            | Self::CellError
            | Self::UnknownEdit
            | Self::EditNotSupported
            | Self::InvalidEdit
            | Self::UnknownField
            | Self::OutsideSheet
            | Self::Protected
            | Self::Locked
            | Self::PivotOutput
            | Self::SplitsSpill
            | Self::NotLoaded
            | Self::NoRoom
            | Self::FileExists
            | Self::FileChanged
            | Self::WorkbookChanged
            | Self::Validation
            | Self::ObjectNotFound
            | Self::CellHasNote
            | Self::CellHasSparkline
            | Self::OverlapsMerge
            | Self::TearsMerge
            | Self::OverlapsTable
            | Self::TearsTable
            | Self::RemovesTableHeader
            | Self::RemovesTableRows
            | Self::TableDoesntFitItsArea
            | Self::FormulaTooLong
            | Self::PartsCellsFromLock
            | Self::TooManyAreas
            | Self::TooManyObjects
            | Self::NameTaken
            | Self::RelatesTableToItself
            | Self::ColumnsAlreadyRelated
            | Self::TablesAlreadyRelated
            | Self::ClosesRelationshipCycle
            | Self::OutputTableTaken
            | Self::JoinsMissingQuery
            | Self::JoinsItself
            | Self::PivotHasProblem
            | Self::PivotsReadDifferentSources
            | Self::OverlapsDashboardItem
            | Self::WrongKindOfSheet
            | Self::SheetWithoutCells
            | Self::ImageNotFound
            | Self::LastVisibleSheet
            | Self::TooManySheets
            | Self::LinkedWorkbookInUse => ProblemSeverity::Error,
            Self::CircularReference
            | Self::SavedResultDiffers
            | Self::NotChecked
            | Self::ValidationAlert => ProblemSeverity::Warning,
            Self::NoSavedResult | Self::NoChange => ProblemSeverity::Info,
        }
    }

    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::FileAccess => "Check that the file exists and that you may open it.",
            Self::NotAWorkbook => "Choose an .xlsx file.",
            Self::OldOrLockedWorkbook => {
                "Open the file in Excel, remove its password, and save it as .xlsx."
            }
            Self::DamagedFile => "Download or export the file again.",
            Self::InvalidWorkbook => "Open the file in Excel and save it again.",
            Self::FileTooLarge => "Raise the limit if you trust the file.",
            Self::TooLargeToSave => "Save fewer sheets or rows.",
            Self::InvalidAddress => "Write cells as in Data!B2:C5.",
            Self::SheetNotFound => "Use the name of a sheet in the workbook.",
            Self::TooManyCells => "Ask for fewer cells.",
            Self::NotCalculated => "Recalculate the workbook in Excel.",
            Self::FormulaSyntax => {
                "Correct the formula. If Excel accepts it, recalculate the workbook there."
            }
            Self::UnknownName => {
                "Check the spelling. If it is a macro or an add-in, recalculate the workbook in Excel."
            }
            Self::CellError => "Correct the formula or a cell it reads.",
            Self::CircularReference => {
                "Change a formula in the circle so that it no longer reads its own result."
            }
            Self::SavedResultDiffers => {
                "Recalculate the workbook in Excel and compare the result again."
            }
            Self::NoSavedResult => "Open the workbook in Excel and save it again.",
            Self::UnknownEdit => "Use an action such as writeCells or clearCells.",
            Self::EditNotSupported => "Use writeCells or clearCells, or make this change in Excel.",
            Self::InvalidEdit => "Correct the edit and send the whole list again.",
            Self::UnknownField => "Check the spelling, or leave the field out.",
            Self::OutsideSheet => "Choose cells inside the sheet.",
            Self::Protected | Self::Locked => "Write to other cells.",
            Self::PivotOutput => "Change the pivot table, or write beside it.",
            Self::SplitsSpill => "Clear the cell that holds the formula.",
            Self::NotLoaded => "Load the cells, then make the edit again.",
            Self::NoRoom => "Save the changes, or edit fewer cells.",
            Self::NoChange => "Nothing needs to be done.",
            Self::NotChecked => "Look at the cells in Excel.",
            Self::FileExists => "Choose another name for the new file.",
            Self::FileChanged => "Run the command again, with the file as it is now.",
            Self::WorkbookChanged => "Check the edits again. Their cells may have moved.",
            Self::Validation => "Write a value that the rule of the cell allows.",
            Self::ValidationAlert => "Check the value. The rule warns about it and doesn't refuse it.",
            Self::ObjectNotFound => "Read the objects again. Somebody may have removed it.",
            Self::CellHasNote => "Change the note that is there, or remove it first.",
            Self::CellHasSparkline => "Choose a cell without a sparkline.",
            Self::OverlapsMerge => "Unmerge those cells first.",
            Self::TearsMerge => "Move all merged cells, or unmerge them first.",
            Self::OverlapsTable => "Choose cells outside the table.",
            Self::TearsTable => "Move whole rows of the table, or the whole table.",
            Self::RemovesTableHeader => "Remove the whole table, or keep its header.",
            Self::RemovesTableRows => "Keep one row, or remove the whole table.",
            Self::TableDoesntFitItsArea => "Give the table one column for each column of its area, and a row for data.",
            Self::FormulaTooLong => "Shorten the formula first.",
            Self::PartsCellsFromLock => "Move whole rows.",
            Self::TooManyAreas => "Use fewer areas.",
            Self::TooManyObjects | Self::TooManySheets => "Remove some first.",
            Self::NameTaken => "Choose another name.",
            Self::RelatesTableToItself => "Choose two tables.",
            Self::ColumnsAlreadyRelated => "Change the relationship that is there.",
            Self::TablesAlreadyRelated | Self::ClosesRelationshipCycle => "Make one of the relationships inactive.",
            Self::OutputTableTaken => "Load the query to another table.",
            Self::JoinsMissingQuery => "Add that query first.",
            Self::JoinsItself => "Join another query.",
            Self::PivotHasProblem => "Correct the pivot table.",
            Self::PivotsReadDifferentSources => "Choose pivot tables with one source.",
            Self::OverlapsDashboardItem => "Choose a free place.",
            Self::WrongKindOfSheet => "Choose another sheet.",
            Self::SheetWithoutCells => "Choose a worksheet.",
            Self::ImageNotFound => "Add the image first.",
            Self::LastVisibleSheet => "Add or show another sheet first.",
            Self::LinkedWorkbookInUse => {
                "Use breakLinks to keep the values in place of the formulas, and change the names."
            }
        }
    }
}

checked_list! {
    Places of A1Reference, up to PLACES_MAX
}

/// Enough for every second row of a large paste, and an answer stays small enough
/// to send.
const PLACES_MAX: usize = 10_000;

impl Places {
    pub(crate) fn on_sheet(name: &str, areas: &[Area]) -> Self {
        let listed = areas.iter().take(PLACES_MAX);
        Self(
            listed
                .map(|area| A1Reference::new(Some(name), *area))
                .collect(),
        )
    }
}

record! {
    ProblemObject {
        object_type: ObjectType = "type",
        id: ObjectId = "id",
        name: Option<String> = "name",
    }
}

record! {
    /// Something a person or a program should know about a call: why it was
    /// refused, or what is not as it should be although it did its work.
    Problem {
        code: ProblemCode = "code",
        severity: ProblemSeverity = "severity",
        /// Which edit of a list, from 0.
        edit_index: Option<u32> = "editIndex",
        /// The cells it is about. With a count, the first place.
        location: Option<A1Reference> = "location",
        /// How many places, when there are several.
        count: Option<u32> = "count",
        /// The first of them, for protected cells.
        places: Option<Places> = "places",
        object: Option<ProblemObject> = "object",
        /// Something in the file is gone after the call, or would be.
        is_lossy: bool = "lossy",
        /// Excel gives another result here, even for a correct workbook.
        differs_from_excel: bool = "excelDiffers",
        message: String = "message",
        hint: String = "hint",
    }
}

impl Problem {
    /// The severity and the hint come from the code.
    #[must_use]
    pub fn new(code: ProblemCode, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: code.severity(),
            edit_index: None,
            location: None,
            count: None,
            places: None,
            object: None,
            is_lossy: false,
            differs_from_excel: false,
            message: message.into(),
            hint: code.hint().to_owned(),
        }
    }

    #[must_use]
    pub fn at(self, location: A1Reference) -> Self {
        Self {
            location: Some(location),
            ..self
        }
    }

    #[must_use]
    pub fn in_edit(self, index: u32) -> Self {
        Self {
            edit_index: Some(index),
            ..self
        }
    }

    #[must_use]
    pub fn about(self, object: ProblemObject) -> Self {
        Self {
            object: Some(object),
            ..self
        }
    }

    /// Milder than its code, because the rest was done.
    #[must_use]
    pub fn as_warning(self) -> Self {
        Self {
            severity: ProblemSeverity::Warning,
            ..self
        }
    }

    /// In place of the hint that the code gives.
    #[must_use]
    pub fn with_hint(self, hint: impl Into<String>) -> Self {
        Self {
            hint: hint.into(),
            ..self
        }
    }

    /// One place needs no count.
    #[must_use]
    pub fn in_places(self, count: u32) -> Self {
        Self {
            count: (count > 1).then_some(count),
            ..self
        }
    }
}

#[cfg(test)]
mod tests;
