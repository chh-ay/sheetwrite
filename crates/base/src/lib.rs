//! What every Sheetwrite crate means by a cell, its place and its errors, and
//! how numbers convert. It depends on no other crate, reads no clock and knows
//! no workbook: whether a cell lies on its sheet is the sheet's to say.

/// Rows, columns, cells and rectangles of cells.
pub mod area;
/// The error values of cells and calculations.
pub mod cell_error;
/// The kinds of content a cell can hold, as stored and transferred.
pub mod cell_kind;
/// Number conversions, integer division and decimal numbers as Excel reads them.
pub mod number_conversion;

#[cfg(test)]
mod area_tests;

pub use area::Area;
pub use area::CellPos;
pub use area::Col;
pub use area::Row;
pub use cell_error::CellError;
