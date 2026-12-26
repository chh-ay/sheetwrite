//! Where something is: cells, areas, lines, and `A1` as text.

pub mod a1_notation;
#[cfg(test)]
mod a1_notation_tests;
pub(crate) mod area;
#[cfg(test)]
mod area_tests;
pub(crate) mod lines;

pub use area::Area;
pub use area::CellPos;
pub use area::Col;
pub use area::Row;
pub use lines::Axis;
pub use lines::Lines;
