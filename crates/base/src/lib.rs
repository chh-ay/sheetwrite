//! What every Sheetwrite crate means by a cell, its place and its errors, and
//! how numbers convert. It depends on no other crate, reads no clock and knows
//! no workbook: whether a cell lies on its sheet is the sheet's to say.

mod area;
mod cell_error;
mod cell_kind;
mod excel_decimal;
/// Conversions between number types, and integer division.
pub mod number_conversion;
mod shift;

#[cfg(test)]
mod area_tests;
#[cfg(test)]
mod excel_decimal_tests;
#[cfg(test)]
mod shift_tests;

pub use area::{Area, Axis, CellPos, Col, Row, Span};
pub use cell_error::CellError;
pub use cell_kind::CellKind;
pub use excel_decimal::excel_decimal;
pub use excel_decimal::ExcelDecimal;
pub use shift::{Carried, Cut, LineShift, Lines, Shift};

// These go when the engine's storage takes a `CellKind`.
pub use cell_kind::is_source_kind;
pub use cell_kind::KIND_BOOL;
pub use cell_kind::KIND_EMPTY;
pub use cell_kind::KIND_ERROR;
pub use cell_kind::KIND_FORMULA;
pub use cell_kind::KIND_NUMBER;
pub use cell_kind::KIND_STRING;
pub use cell_kind::LITERAL_KIND_BITS;
