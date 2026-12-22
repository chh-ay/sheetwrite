use crate::address::A1Reference;
use crate::ids::ObjectId;
use crate::object_type::ObjectType;
use crate::record::{choice, record};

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
            | Self::CellError => ProblemSeverity::Error,
            Self::CircularReference | Self::SavedResultDiffers => ProblemSeverity::Warning,
            Self::NoSavedResult => ProblemSeverity::Info,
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
        }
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
