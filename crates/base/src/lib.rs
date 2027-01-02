//! What every Sheetwrite crate means by a cell, its place and its errors, and
//! how numbers convert. It depends on no other crate, reads no clock and knows
//! no workbook: whether a cell lies on its sheet is the sheet's to say.

pub mod a1_notation;
mod area;
pub mod calendar;
mod cell_error;
mod cell_kind;
mod excel_decimal;
pub mod format_code;
mod json;
mod lines;
mod name_key;
mod name_letters;
pub mod number_conversion;
mod number_key;
mod runs;

mod shift;
mod text_order;
pub mod windows_1252;

#[cfg(test)]
mod a1_notation_tests;
#[cfg(test)]
mod area_tests;
#[cfg(test)]
mod calendar_tests;
#[cfg(test)]
mod excel_decimal_tests;
#[cfg(test)]
mod json_tests;
#[cfg(test)]
mod name_key_tests;
#[cfg(test)]
mod runs_tests;

#[cfg(test)]
mod shift_tests;
#[cfg(test)]
mod text_order_tests;

pub use area::{Area, CellPos, Col, Row};
pub use cell_error::CellError;
pub use cell_kind::CellKind;
pub use excel_decimal::{excel_decimal, ExcelDecimal};
pub use json::{JsonError, JsonKind, JsonReader, NextKey};
pub use lines::{Axis, Lines};
pub use name_key::{name_key, same_local_name, same_name, sheet_name_key, NameKey, SheetNameKey};
pub use name_letters::{is_in_name, is_letter_or_digit, starts_name};
pub use number_key::NumberKey;
pub use runs::{HeapBytes, Runs};
pub use shift::{Carried, Cut, CutAway, LineMove, LineShift, PartShift, Shift};
pub use text_order::{compare_texts, push_text_key};

// These go when the engine's storage takes a `CellKind`.
pub use cell_kind::{
    is_source_kind, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
    LITERAL_KIND_BITS,
};
