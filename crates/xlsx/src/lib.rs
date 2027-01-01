//! Reads and writes Excel workbooks (`.xlsx`).
//!
//! [`WorkbookReader`] reads the sheets and their cells. Below it is the container: a ZIP archive of
//! parts, the relationships between the parts, and the XML inside them.

mod active_filter;
mod address;
mod columns;
mod data_model;
mod date_system;
mod date_text;
mod defined_names;
mod distinct_texts;
mod error;
mod escaped_text;
mod fields;
mod file_words;
mod formats;
mod input;
mod limits;
mod linked_workbooks;
#[cfg(test)]
mod names_and_tables_tests;
mod number;
mod package;
mod part_name;
mod pivot_areas;
#[cfg(test)]
mod pivot_areas_tests;
mod problem;
mod rich_errors;
mod rows;
mod shared_strings;
mod sheet;
mod sheet_settings;
mod skipped;
mod spreadsheet;
mod subjects;
mod tables;
#[cfg(test)]
mod tests;
mod workbook;
#[cfg(test)]
mod workbook_tests;
mod workbook_writer;
mod xml;
mod zip;

pub use columns::{ColumnSettings, ColumnWidth};
pub use data_model::definitions::{
    ColumnName, Definitions, FormulaDefinition, HierarchyDefinition, LeftOut, LeftOuts,
    ReadDefinitions, RelationshipDefinition, TableDefinition,
};
pub use data_model::model_writer::BuiltModel;
pub use data_model::new_model::{
    ColumnPlace, NewModel, PivotMeasure, PlacedTable, RowsOf, Summary, TableQuery,
};
pub use data_model::table_sources::TableSource;
pub use data_model::MeasureChange;
pub use data_model::{ModelReader, TableLayout};
pub use date_system::DateSystem;
pub use defined_names::DefinedName;
pub use error::{
    ChangeFault, Error, ErrorKind, Excess, ModelFault, PackageFault, Result, SheetFault, XmlFault,
    ZipFault,
};
pub use formats::NewFormats;
pub use input::Input;
pub use limits::Limits;
pub use linked_workbooks::{LinkedCell, LinkedName, LinkedSheet, LinkedValue, LinkedWorkbook};
pub use package::relationships::{Relationship, Target};
pub use package::{NewPart, PackageReader, PackageWriter};
pub use pivot_areas::PivotAreas;
pub use rows::{RowHeight, RowSettings};
pub use sheet::{
    CellChange, ErrorReason, FileFormula, FormulaKind, FormulaText, NewContent, PlacedBlock,
    SheetReader, SpillObstacle, WrittenCell, WrittenFormula, WrittenValue,
};
pub use tables::{ColumnFormula, ColumnTotal, Table, TableColumn, TotalFunction};
pub use workbook::{PartSheetReader, Sheet, SheetChanges, Visibility, WorkbookReader};
pub use workbook_writer::{
    ExtraPart, NewRelationship, NewSheet, NewWorkbook, SheetPieces, SheetWriter, WorkbookPieces,
    WorkbookWriter,
};
pub use xml::reader::{Token, XmlReader};
pub use xml::tag::{Attribute, Attributes, StartTag};
pub use xml::text::RawText;
pub use zip::reader::PartReader;
pub use zip::writer::DeflatedBytes;
