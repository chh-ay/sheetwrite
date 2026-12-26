//! What a workbook contains, and the changes made to it. Formulas are text
//! here: the engine parses them, rewrites them and applies the changes.

mod repeats;
mod sha256;
mod sorted_positions;

/// Addresses, areas, and the ids of columns.
pub mod address;
/// Blocks of cells with their values and formulas, merged cells, notes and links.
pub mod cells;
/// Charts.
pub mod chart;
/// Relationships and measures.
pub mod data_model;
/// The whole document, its objects, their ids, and defined names.
pub mod document;
/// Where an object is on its sheet, pictures, sparklines and the items of a dashboard.
pub mod drawing;
/// Edits, the changes that they make, moved cells and undo.
pub mod edit;
/// Pivot tables and slicers.
pub mod pivot;
/// What is wrong with an edit or a file.
pub mod problem;
/// Saved queries.
pub mod query;
/// How every part is read from JSON and written to it, with its kinds of values.
pub mod record;
/// Conditional formats and data validation.
pub mod rule;
/// Tabs, views, protection, frozen panes and the page setup.
pub mod sheet;
/// The formats of cells, and the sizes and settings of rows and columns.
pub mod style;
/// Tables, filters and sort keys.
pub mod table;
