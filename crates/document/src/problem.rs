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
        /// Something is wrong in the parts of a document that an app or a file of our own gave.
        InvalidDocument = "invalid-document",
        /// The document has something that only a newer version of Sheetwrite knows.
        NewerDocument = "newer-document",
        /// The object needs another one that is gone, so the document opened without it.
        ObjectLeftOut = "object-left-out",
        /// The object stays, without what it read or wrote on a sheet that is gone.
        ObjectLostSheet = "object-lost-sheet",
        /// The pivot keeps its last result, and nothing can refresh it.
        PivotSourceGone = "pivot-source-gone",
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
        /// The sheet is protected as a whole and doesn't allow this.
        ProtectedSheet = "protected-sheet",
        /// The structure of the workbook is protected, so its tabs stay as they are.
        ProtectedWorkbook = "protected-workbook",
        PivotOutput = "pivot-output",
        SplitsSpill = "splits-spill",
        /// An undo leaves alone what somebody else wrote since.
        ChangedByOther = "changed-by-other",
        SplitsMerge = "splits-merge",
        SplitsTable = "splits-table",
        /// The cells aren't here yet. For missing code, see [`Self::CodeNotLoaded`].
        NotLoaded = "not-loaded",
        /// The code that reads some of the objects is loaded later than the rest.
        CodeNotLoaded = "code-not-loaded",
        NoRoom = "no-room",
        /// A mistake of Sheetwrite's own. Everything is as it was before the edits.
        InternalFault = "internal-fault",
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
        /// Something in a saved workbook contradicted itself and is corrected.
        Repaired = "repaired",
        ObjectNotFound = "not-found",
        CellHasNote = "cell-has-note",
        CellHasSparkline = "cell-has-sparkline",
        OverlapsMerge = "overlaps-merge",
        /// A merge covers the cell, so its new content was left out.
        UnderMerge = "under-merge",
        OverlapsTable = "overlaps-table",
        RemovesTableHeader = "removes-table-header",
        RemovesTableRows = "removes-table-rows",
        TableDoesntFitItsArea = "table-doesnt-fit-its-area",
        FormulaTooLong = "formula-too-long",
        PartsCellsFromLock = "parts-cells-from-lock",
        TooManyAreas = "too-many-areas",
        TooManyObjects = "too-many-objects",
        TooManyEntries = "too-many-entries",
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
        /// A text became a number that can't hold all of its digits, such as a card number.
        LostDigits = "lost-digits",
        /// A text that looks like a phone number, `+49-170-1234567`, became a formula.
        CalculatedLikeASum = "calculated-like-a-sum",
        /// Text with formatting of its own inside the cell; only the text is kept.
        RichText = "rich-text",
        /// A reading aid over the text, as Japanese workbooks have.
        PhoneticText = "phonetic-text",
        /// A date as text (`t="d"`) that is no date, kept as that text.
        DateText = "date-text",
        /// An error this program doesn't know, kept as `#VALUE!`.
        UnknownErrorValue = "unknown-error-value",
        /// The results of a what-if data table; they are kept as values.
        DataTable = "data-table",
        /// A value in a format that this program doesn't know or Excel can't have; it is left
        /// unset.
        UnknownFormat = "unknown-format",
        /// The workbook has more formats than a file can hold, so cells lost a part of theirs.
        SimplifiedFormat = "simplified-format",
        /// Cells that follow a named style such as Good. They keep its look, but no longer follow
        /// it.
        NamedStyle = "named-style",
        /// Cells whose text was typed after an apostrophe; the text is kept.
        Apostrophe = "apostrophe",
        /// A name that stands for a macro. Its formula, mostly `#REF!`, says nothing.
        MacroName = "macro-name",
        /// A link to a running program (DDE or OLE). Formulas that use it have only their saved
        /// result.
        ProgramLink = "program-link",
        /// A formula whose area has cells of another one's area. Those cells keep their saved
        /// values.
        OverlappingArray = "overlapping-array",
        /// A total of a table column that this program doesn't know. The cell below keeps its
        /// formula.
        UnknownTotal = "unknown-total",
        NameNotLoaded = "name-not-loaded",
        TableNotLoaded = "table-not-loaded",
        /// A relationship, a measure or another object of Excel's data model.
        ModelObjectNotLoaded = "model-object-not-loaded",
        /// Excel can't hold the data model as it is, so a file has only this program's own copy.
        ModelNotWritten = "model-not-written",
        /// The data model in a file is written anew and doesn't have something that the old one had.
        ModelPartLost = "model-part-lost",
        /// Another workbook with the same file name as one before it.
        LinkedWorkbookNotLoaded = "linked-workbook-not-loaded",
        /// The saved values of a sheet of another workbook, such as `[Budget.xlsx]Annual`.
        LinkedValuesNotLoaded = "linked-values-not-loaded",
        /// A spill needs more blank cells than a file gets, so it shows `#SPILL!`.
        SpillNeedsRoom = "spill-needs-room",
        /// The cell has the saved result, or the text of the formula if the file has none.
        FormulaNotLoaded = "formula-not-loaded",
        /// As [`Self::FormulaNotLoaded`], for a formula that reads another workbook or live data.
        OutsideFormulaNotLoaded = "outside-formula-not-loaded",
        /// Excel would remove the formula, so its cell has only the value.
        RefusedFormula = "refused-formula",
        /// The formula reads live data from outside, such as `RTD`. A file must not start that
        /// where it is opened, so the cell has the formula's text.
        LiveDataFormula = "live-data-formula",
        /// A typed `#GETTING_DATA`, which a file can't hold, was written as `#N/A`.
        GettingData = "getting-data",
        /// Content that no formula and no edit depends on.
        ContentNotRead = "content-not-read",
        /// Content that any formula can depend on, and all that nobody knows.
        CalculationContentNotRead = "calculation-content-not-read",
        HiddenRowsNotRead = "hidden-rows-not-read",
        PivotTableNotRead = "pivot-table-not-read",
        /// The names under which Excel keeps print areas, print titles and filters.
        ExcelNameNotRead = "excel-name-not-read",
        /// The sheet stays locked, and no password opens it.
        DamagedPassword = "damaged-password",
        /// Without it, the sheet can't be unlocked.
        PasswordNeeded = "password-needed",
        WrongPassword = "wrong-password",
        /// The file guards its password in a way that isn't known here.
        UnsupportedPassword = "unsupported-password",
        /// Rules and merged cells, against which Excel would check an edit.
        EditRulesNotRead = "edit-rules-not-read",
    }
}

const LOST_DIGITS_HINT: &str = "To keep a card or account number whole, give the cells the format Text first, and enter it again.";
const LIKE_A_SUM_HINT: &str =
    "To keep what was typed, give the cells the format Text first, and enter it again.";

/// In the order in which they were found.
pub type Problems = Vec<Problem>;

/// Which formulas can give another result because of a problem with a file's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffectedFormulas {
    None,
    /// Only those that call one of these functions.
    Calling(&'static [&'static str]),
    Any,
}

impl ProblemCode {
    #[expect(
        clippy::too_many_lines,
        reason = "one table with a severity for each code"
    )]
    #[must_use]
    pub const fn severity(self) -> ProblemSeverity {
        match self {
            Self::FileAccess
            | Self::NotAWorkbook
            | Self::OldOrLockedWorkbook
            | Self::DamagedFile
            | Self::InvalidWorkbook
            | Self::InvalidDocument
            | Self::NewerDocument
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
            | Self::ProtectedSheet
            | Self::ProtectedWorkbook
            | Self::PasswordNeeded
            | Self::WrongPassword
            | Self::UnsupportedPassword
            | Self::PivotOutput
            | Self::SplitsSpill
            | Self::ChangedByOther
            | Self::SplitsMerge
            | Self::SplitsTable
            | Self::NotLoaded
            | Self::CodeNotLoaded
            | Self::NoRoom
            | Self::InternalFault
            | Self::FileExists
            | Self::FileChanged
            | Self::WorkbookChanged
            | Self::Validation
            | Self::ObjectNotFound
            | Self::CellHasNote
            | Self::CellHasSparkline
            | Self::OverlapsMerge
            | Self::OverlapsTable
            | Self::RemovesTableHeader
            | Self::RemovesTableRows
            | Self::TableDoesntFitItsArea
            | Self::FormulaTooLong
            | Self::PartsCellsFromLock
            | Self::TooManyAreas
            | Self::TooManyObjects
            | Self::TooManyEntries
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
            | Self::TooManySheets => ProblemSeverity::Error,
            Self::ObjectLeftOut
            | Self::ObjectLostSheet
            | Self::PivotSourceGone
            | Self::CircularReference
            | Self::SavedResultDiffers
            | Self::NotChecked
            | Self::ValidationAlert
            | Self::UnderMerge
            | Self::Repaired
            | Self::LostDigits
            | Self::RichText
            | Self::PhoneticText
            | Self::DateText
            | Self::UnknownErrorValue
            | Self::DataTable
            | Self::UnknownFormat
            | Self::SimplifiedFormat
            | Self::NamedStyle
            | Self::Apostrophe
            | Self::MacroName
            | Self::ProgramLink
            | Self::OverlappingArray
            | Self::UnknownTotal
            | Self::NameNotLoaded
            | Self::TableNotLoaded
            | Self::ModelObjectNotLoaded
            | Self::ModelNotWritten
            | Self::ModelPartLost
            | Self::LinkedWorkbookNotLoaded
            | Self::LinkedValuesNotLoaded
            | Self::SpillNeedsRoom
            | Self::FormulaNotLoaded
            | Self::OutsideFormulaNotLoaded
            | Self::RefusedFormula
            | Self::LiveDataFormula
            | Self::GettingData
            | Self::ContentNotRead
            | Self::CalculationContentNotRead
            | Self::HiddenRowsNotRead
            | Self::PivotTableNotRead
            | Self::ExcelNameNotRead
            | Self::DamagedPassword
            | Self::EditRulesNotRead => ProblemSeverity::Warning,
            Self::NoSavedResult | Self::NoChange | Self::CalculatedLikeASum => {
                ProblemSeverity::Info
            }
        }
    }

    /// For the codes of a file's content. A code that isn't named here counts as able to change any
    /// result, so a new one can't make a recalculation wrong unnoticed.
    #[must_use]
    pub const fn affected_formulas(self) -> AffectedFormulas {
        if matches!(
            self,
            Self::ObjectLeftOut
                | Self::ObjectLostSheet
                | Self::PivotSourceGone
                | Self::RichText
                | Self::UnknownFormat
                | Self::SimplifiedFormat
                | Self::NamedStyle
                | Self::Apostrophe
                | Self::UnknownTotal
                | Self::ContentNotRead
                | Self::DamagedPassword
                | Self::EditRulesNotRead
        ) {
            return AffectedFormulas::None;
        }

        AffectedFormulas::Calling(if matches!(self, Self::PhoneticText) {
            &["PHONETIC"]
        } else if matches!(self, Self::HiddenRowsNotRead) {
            &["SUBTOTAL", "AGGREGATE"]
        } else if matches!(self, Self::PivotTableNotRead) {
            &["GETPIVOTDATA"]
        } else if matches!(self, Self::ExcelNameNotRead) {
            &["INDIRECT"]
        } else {
            return AffectedFormulas::Any;
        })
    }

    #[expect(clippy::too_many_lines, reason = "one table with a hint for each code")]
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
            Self::InvalidDocument => "Correct this place, then open the document again.",
            Self::NewerDocument => "Open it with a newer version of Sheetwrite.",
            Self::ObjectLeftOut => "Add it again if you still need it.",
            Self::ObjectLostSheet => "Choose other cells for it, or delete it.",
            Self::PivotSourceGone => "Choose another source for the pivot, or delete it.",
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
            Self::ProtectedSheet => "Take the protection off the sheet first.",
            Self::ProtectedWorkbook => "Take the protection off the workbook first.",
            Self::PivotOutput => "Change the pivot table, or write beside it.",
            Self::SplitsSpill => "Clear the cell that holds the formula.",
            Self::ChangedByOther => "Change the cells by hand if you want the old values.",
            Self::SplitsMerge => "Take all merged cells, or unmerge them first.",
            Self::SplitsTable => "Take the whole table, or whole rows of it below its header.",
            Self::NotLoaded => "Load the cells, then make the edit again.",
            Self::CodeNotLoaded => "Do the same again once that code is there.",
            Self::NoRoom => "Save the changes, or edit fewer cells.",
            Self::InternalFault => "Report this message, with the edit that led to it.",
            Self::NoChange | Self::Apostrophe => "Nothing needs to be done.",
            Self::NotChecked | Self::UnknownErrorValue => "Look at the cells in Excel.",
            Self::FileExists => "Choose another name for the new file.",
            Self::FileChanged => "Run the command again, with the file as it is now.",
            Self::WorkbookChanged => "Check the edits again. Their cells may have moved.",
            Self::Validation => "Write a value that the rule of the cell allows.",
            Self::ValidationAlert => "Check the value. The rule warns about it and doesn't refuse it.",
            Self::Repaired => "Check the correction, then save the workbook.",
            Self::ObjectNotFound => "Read the objects again. Somebody may have removed it.",
            Self::CellHasNote => "Change the note that is there, or remove it first.",
            Self::CellHasSparkline => "Choose a cell without a sparkline.",
            Self::OverlapsMerge => "Unmerge those cells first.",
            Self::UnderMerge => "Write to the first cell of the merge, or unmerge it first.",
            Self::OverlapsTable => "Choose cells outside the table.",
            Self::RemovesTableHeader => "Remove the whole table, or keep its header.",
            Self::RemovesTableRows => "Keep one row, or remove the whole table.",
            Self::TableDoesntFitItsArea => "Give the table one column for each column of its area, and a row for data.",
            Self::FormulaTooLong => "Shorten the formula first.",
            Self::PartsCellsFromLock => "Insert, delete or move whole rows or columns instead.",
            Self::TooManyAreas => "Use fewer areas.",
            Self::TooManyObjects | Self::TooManyEntries | Self::TooManySheets => "Remove some first.",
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
            Self::LostDigits => LOST_DIGITS_HINT,
            Self::CalculatedLikeASum => LIKE_A_SUM_HINT,
            Self::RichText | Self::PhoneticText => "Keep the original file if you need it.",
            Self::DateText => "Type the date again.",
            Self::DataTable => "Keep the original file if you need it to recalculate.",
            Self::UnknownFormat => "Check how the cells look, and format them again.",
            Self::SimplifiedFormat => "Use fewer different formats, and save again.",
            Self::NamedStyle => "Change the format of the cells directly.",
            Self::MacroName => "Run the macros in Excel. They stay in the file.",
            Self::ProgramLink => "Update the data in Excel.",
            Self::OverlappingArray => "Move one of the formulas.",
            Self::UnknownTotal => "Choose the total again.",
            Self::NameNotLoaded => "Check what the name refers to in Excel.",
            Self::TableNotLoaded => "Make the table again from its cells.",
            Self::ModelObjectNotLoaded => "Make it again in the data model.",
            Self::ModelNotWritten => "Change it in the data model, and save again.",
            Self::ModelPartLost => "Keep a copy of the old file, or make it again in Excel.",
            Self::LinkedWorkbookNotLoaded => "Rename one of the files, and link it again in Excel.",
            Self::LinkedValuesNotLoaded => "Copy the values you need into this workbook.",
            Self::SpillNeedsRoom => "Make the formula return fewer rows or columns.",
            Self::FormulaNotLoaded => "Correct the formula, or calculate it in Excel.",
            Self::OutsideFormulaNotLoaded => "Update it in Excel.",
            Self::RefusedFormula => "Correct the formula and save again.",
            Self::LiveDataFormula => "Enter the formula again in Excel.",
            Self::GettingData => "Wait until the data is there, and save again.",
            Self::ContentNotRead | Self::CalculationContentNotRead | Self::HiddenRowsNotRead | Self::PivotTableNotRead | Self::ExcelNameNotRead | Self::EditRulesNotRead => "Look at them in Excel.",
            Self::PasswordNeeded | Self::WrongPassword => "Ask whoever protected the sheet for it.",
            Self::UnsupportedPassword | Self::DamagedPassword => "Use Excel, or an earlier copy.",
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
        /// How many places have it.
        count: u32 = "count",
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
            count: 1,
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

    #[must_use]
    pub fn in_places(self, count: u32) -> Self {
        Self { count, ..self }
    }
}

#[cfg(test)]
mod tests;
