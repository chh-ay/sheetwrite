//! What every Sheetwrite crate means by a cell, its place and its errors, and
//! how numbers convert. It depends on no other crate, reads no clock and knows
//! no workbook: whether a cell lies on its sheet is the sheet's to say.

/// Days and dates.
pub mod calendar;
/// Excel's number format codes.
pub mod format_code;
/// Reading JSON.
pub mod json;
/// Numbers: safe conversions, and Excel's 15 digits.
pub mod number;
/// Where something is: cells, areas, lines, and `A1` as text.
pub mod place;
/// Where cells are after an edit that moves them.
pub mod shift;
/// Which texts are equal, and which comes first.
pub mod text;
/// What a cell can hold: its kind, and Excel's errors.
pub mod value;
