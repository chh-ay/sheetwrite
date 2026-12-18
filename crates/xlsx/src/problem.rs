//! What a read did not keep as the file had it. A [`Problem`] never stops a
//! read: the call did its work, and the caller is told what differs. What
//! stops a read is a [`crate::Error`].

use crate::reference::CellAddress;

/// Problems one reader keeps; a hostile file cannot make the list grow past it.
pub(crate) const PROBLEMS_MAX: usize = 64;

/// One thing a reader changed or dropped, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    /// What happened.
    pub code: ProblemCode,
    /// The cell it happened in, when it is about one cell. The part and the
    /// sheet are those of the reader that reported it.
    pub cell: Option<CellAddress>,
}

/// How much a problem matters to the person who opened the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The workbook reads as in Excel; a detail of the file was not kept.
    Info,
    /// What the workbook shows or stores differs from the file.
    Warning,
}

/// The problems this crate's readers report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemCode {
    /// Text with formatted runs was read as plain text.
    RichTextFlattened,
    /// Phonetic guide text beside a string was left out.
    PhoneticTextDropped,
}

impl ProblemCode {
    /// The stable code, safe to match on and to log.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::RichTextFlattened => "xlsx-rich-text-flattened",
            Self::PhoneticTextDropped => "xlsx-phonetic-text-dropped",
        }
    }

    /// How much it matters.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::RichTextFlattened => Severity::Warning,
            Self::PhoneticTextDropped => Severity::Info,
        }
    }

    /// Whether data or formatting of the file was not kept.
    #[must_use]
    pub const fn lossy(self) -> bool {
        match self {
            Self::RichTextFlattened | Self::PhoneticTextDropped => true,
        }
    }

    /// Whether the workbook now shows something other than Excel shows for the file.
    #[must_use]
    pub const fn excel_differs(self) -> bool {
        match self {
            Self::RichTextFlattened => true,
            Self::PhoneticTextDropped => false,
        }
    }

    /// One English sentence that says what happened.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::RichTextFlattened => "Text with several formats was read as plain text",
            Self::PhoneticTextDropped => "Phonetic guide text was left out",
        }
    }

    /// What to do about it, in user terms.
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::RichTextFlattened => "Format the whole cell, or keep the original file",
            Self::PhoneticTextDropped => "Keep the original file if the guides matter",
        }
    }
}

/// Records `code` at `cell` unless the list is full.
pub(crate) fn report(problems: &mut Vec<Problem>, code: ProblemCode, cell: Option<CellAddress>) {
    if problems.len() < PROBLEMS_MAX {
        problems.push(Problem { code, cell });
    }
}
