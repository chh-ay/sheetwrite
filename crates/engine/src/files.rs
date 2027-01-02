//! Files to sheets and sheets to files. The formats themselves are crates
//! without cells; this module turns what they read into cells and gives them
//! cells to write.

pub mod csv;
pub mod document;
pub mod xlsx;
