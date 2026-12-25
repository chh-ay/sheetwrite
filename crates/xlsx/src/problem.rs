//! What the reader keeps in another form than the file has it. What nothing reads is in `skipped`.

use sheetwrite_document::{FileProblems, Loss, ProblemCode};

pub(crate) const RICH_TEXT: Loss<'static> = (ProblemCode::RichText, "formats inside a text");
pub(crate) const PHONETIC_TEXT: Loss<'static> = (ProblemCode::PhoneticText, "phonetic guides");
pub(crate) const DATE_TEXT: Loss<'static> = (ProblemCode::DateText, "dates in an unknown form");
pub(crate) const UNKNOWN_ERROR: Loss<'static> =
    (ProblemCode::UnknownErrorValue, "unknown error values");
pub(crate) const DATA_TABLE: Loss<'static> = (ProblemCode::DataTable, "what-if data tables");
pub(crate) const UNKNOWN_FORMAT: Loss<'static> = (
    ProblemCode::UnknownFormat,
    "formats this program doesn't know",
);
pub(crate) const NAMED_STYLE: Loss<'static> = (ProblemCode::NamedStyle, "links to named styles");
pub(crate) const APOSTROPHE: Loss<'static> = (ProblemCode::Apostrophe, "apostrophes before a text");
pub(crate) const MACRO_NAME: Loss<'static> = (ProblemCode::MacroName, "names of macros");
pub(crate) const PROGRAM_LINK: Loss<'static> =
    (ProblemCode::ProgramLink, "links to running programs");
pub(crate) const OVERLAPPING_ARRAY: Loss<'static> =
    (ProblemCode::OverlappingArray, "overlapping array formulas");
pub(crate) const UNKNOWN_TOTAL: Loss<'static> =
    (ProblemCode::UnknownTotal, "unknown totals of tables");

pub(crate) fn known<T>(problems: &mut FileProblems, value: Option<T>) -> Option<T> {
    if value.is_none() {
        problems.report(UNKNOWN_FORMAT, None);
    }

    value
}
