//! Reads and writes Excel workbooks (`.xlsx`).
//!
//! [`WorkbookReader`] reads the sheets and their cells. Below it is the container: a ZIP archive of
//! parts, the relationships between the parts, and the XML inside them.

mod active_filter;
mod address;
mod columns;
mod convert;
mod date_system;
mod date_text;
mod defined_names;
mod distinct_texts;
mod error;
mod escaped_text;
mod input;
mod limits;
mod linked_workbooks;
#[cfg(test)]
mod names_and_tables_tests;
mod number;
mod package;
mod part_name;
mod problem;
mod rich_errors;
mod rows;
mod shared_strings;
mod sheet;
mod skipped;
mod spreadsheet;
mod styles;
#[cfg(test)]
mod styles_tests;
mod tables;
#[cfg(test)]
mod tests;
mod workbook;
#[cfg(test)]
mod workbook_tests;
mod workbook_writer;
mod xml;
mod zip;

pub use columns::ColumnSettings;
pub use columns::ColumnWidth;
pub use date_system::DateSystem;
pub use defined_names::DefinedName;
pub use error::ChangeFault;
pub use error::Error;
pub use error::ErrorKind;
pub use error::Excess;
pub use error::PackageFault;
pub use error::Result;
pub use error::SheetFault;
pub use error::XmlFault;
pub use error::ZipFault;
pub use input::Input;
pub use limits::Limits;
pub use linked_workbooks::LinkedCell;
pub use linked_workbooks::LinkedName;
pub use linked_workbooks::LinkedSheet;
pub use linked_workbooks::LinkedValue;
pub use linked_workbooks::LinkedWorkbook;
pub use package::relationships::Relationship;
pub use package::relationships::Target;
pub use package::NewPart;
pub use package::PackageReader;
pub use package::PackageWriter;
pub use rows::RowHeight;
pub use rows::RowSettings;
pub use sheet::CellChange;
pub use sheet::ErrorReason;
pub use sheet::FileFormula;
pub use sheet::FormulaKind;
pub use sheet::FormulaText;
pub use sheet::NewContent;
pub use sheet::PlacedBlock;
pub use sheet::SheetReader;
pub use sheet::SpillObstacle;
pub use sheet::WrittenCell;
pub use sheet::WrittenFormula;
pub use sheet::WrittenValue;
pub use tables::ColumnFormula;
pub use tables::ColumnTotal;
pub use tables::Table;
pub use tables::TableColumn;
pub use tables::TotalFunction;
pub use workbook::PartSheetReader;
pub use workbook::Sheet;
pub use workbook::SheetChanges;
pub use workbook::Visibility;
pub use workbook::WorkbookReader;
pub use workbook_writer::CellFormats;
pub use workbook_writer::ExtraPart;
pub use workbook_writer::NewRelationship;
pub use workbook_writer::NewSheet;
pub use workbook_writer::NewWorkbook;
pub use workbook_writer::SheetPieces;
pub use workbook_writer::SheetWriter;
pub use workbook_writer::WorkbookPieces;
pub use workbook_writer::WorkbookWriter;
pub use xml::reader::Token;
pub use xml::reader::XmlReader;
pub use xml::tag::Attribute;
pub use xml::tag::Attributes;
pub use xml::tag::StartTag;
pub use xml::text::RawText;
pub use zip::reader::PartReader;
pub use zip::writer::DeflatedBytes;
