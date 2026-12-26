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
mod shift;
mod text_order;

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
mod shift_tests;
#[cfg(test)]
mod text_order_tests;

pub use area::Area;
pub use area::CellPos;
pub use area::Col;
pub use area::Row;
pub use cell_error::CellError;
pub use cell_kind::CellKind;
pub use excel_decimal::excel_decimal;
pub use excel_decimal::ExcelDecimal;
pub use json::JsonError;
pub use json::JsonKind;
pub use json::JsonReader;
pub use json::NextKey;
pub use lines::Axis;
pub use lines::Lines;
pub use name_key::name_key;
pub use name_key::same_local_name;
pub use name_key::same_name;
pub use name_key::sheet_name_key;
pub use name_key::NameKey;
pub use name_key::SheetNameKey;
pub use name_letters::is_in_name;
pub use name_letters::is_letter_or_digit;
pub use name_letters::starts_name;
pub use number_key::NumberKey;
pub use shift::Carried;
pub use shift::Cut;
pub use shift::CutAway;
pub use shift::LineMove;
pub use shift::LineShift;
pub use shift::PartShift;
pub use shift::Shift;
pub use text_order::compare_texts;
pub use text_order::equal_texts;
pub use text_order::push_text_key;

// These go when the engine's storage takes a `CellKind`.
pub use cell_kind::is_source_kind;
pub use cell_kind::KIND_BOOL;
pub use cell_kind::KIND_EMPTY;
pub use cell_kind::KIND_ERROR;
pub use cell_kind::KIND_FORMULA;
pub use cell_kind::KIND_NUMBER;
pub use cell_kind::KIND_STRING;
pub use cell_kind::LITERAL_KIND_BITS;
