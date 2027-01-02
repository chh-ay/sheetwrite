//! What the reader keeps in another form than the file has it. What nothing reads is in `skipped`.

use sheetwrite_document::{FileProblems, Loss, ProblemCode};

pub(crate) const RICH_TEXT: Loss<'static> = (
    ProblemCode::RichText,
    "Part of a text has its own format, such as one bold word. Only the text was kept.",
);
pub(crate) const PHONETIC_TEXT: Loss<'static> = (
    ProblemCode::PhoneticText,
    "The reading aid above a text was left out.",
);
pub(crate) const DATE_TEXT: Loss<'static> = (
    ProblemCode::DateText,
    "A date in the file can't be read. It was kept as text.",
);
pub(crate) const UNKNOWN_ERROR: Loss<'static> = (
    ProblemCode::UnknownErrorValue,
    "The file has an error that Sheetwrite doesn't know. It is shown as #VALUE!.",
);
pub(crate) const DATA_TABLE: Loss<'static> = (
    ProblemCode::DataTable,
    "A what-if data table was kept as fixed values. It no longer recalculates.",
);
pub(crate) const UNKNOWN_FORMAT: Loss<'static> = (
    ProblemCode::UnknownFormat,
    "A format in the file can't be read. It was left out.",
);
pub(crate) const NAMED_STYLE: Loss<'static> = (
    ProblemCode::NamedStyle,
    "Cells use a named style, such as Good. They keep its look, but no longer follow the style.",
);
pub(crate) const APOSTROPHE: Loss<'static> = (
    ProblemCode::Apostrophe,
    "Text was typed after an apostrophe. The text was kept, the apostrophe wasn't.",
);
pub(crate) const MACRO_NAME: Loss<'static> = (
    ProblemCode::MacroName,
    "A name stands for a macro. Sheetwrite doesn't run macros.",
);
pub(crate) const PROGRAM_LINK: Loss<'static> = (
    ProblemCode::ProgramLink,
    "Formulas read data from another program. They keep their last results.",
);
pub(crate) const OVERLAPPING_ARRAY: Loss<'static> = (
    ProblemCode::OverlappingArray,
    "The results of two formulas overlap. The second one keeps the values from the file.",
);
pub(crate) const UNKNOWN_SETTING: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A setting of the sheet can't be read. It was left out.",
);
pub(crate) const FILTER_SETTING: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A filter of a table can't be read here. Its column was left without one.",
);
pub(crate) const SORT_SETTING: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "How a table was sorted can't be read here. Its rows were kept in their order.",
);
pub(crate) const SHARED_TABLE: Loss<'static> = (
    ProblemCode::TableNotLoaded,
    "A table is in the file twice. The cells of the second were kept.",
);
pub(crate) const TABLE_SETTING: Loss<'static> = (
    ProblemCode::ContentNotRead,
    "A setting of a table can't be read here, such as its alternative text.",
);
pub(crate) const UNKNOWN_TOTAL: Loss<'static> = (
    ProblemCode::UnknownTotal,
    "A total in a table can't be read. The formula in its cell was kept.",
);

pub(crate) fn known<T>(problems: &mut FileProblems, value: Option<T>) -> Option<T> {
    if value.is_none() {
        problems.report(UNKNOWN_FORMAT, None);
    }

    value
}
