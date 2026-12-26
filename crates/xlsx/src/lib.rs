//! Reads and writes Excel workbooks (`.xlsx`).
//!
//! [`WorkbookReader`] reads the sheets and their cells. Below it is the container: a ZIP archive of
//! parts, the relationships between the parts, and the XML inside them.

/// Why a whole file is refused, and the limits for it.
pub mod error;
/// How cells look: `xl/styles.xml`.
pub mod formats;
/// Names that a workbook gives to areas and formulas.
pub mod names;
/// What the reader leaves out or changes.
pub mod problem;
/// The cells of one sheet, its rows and columns, and the texts and errors in them.
pub mod sheet;
/// Tables and their filters.
pub mod tables;
/// A whole workbook file, opened and written, and what it links to.
pub mod workbook;

/// The parts of the file, in their ZIP archive.
mod package;
/// The XML that the parts are written in.
mod xml;

#[cfg(test)]
mod tests;

pub use package::relationships::Relationship;
pub use package::relationships::Target;
pub use package::zip::reader::PartReader;
pub use package::zip::writer::DeflatedBytes;
pub use package::NewPart;
pub use package::PackageReader;
pub use package::PackageWriter;
pub use xml::reader::Token;
pub use xml::reader::XmlReader;
pub use xml::tag::Attribute;
pub use xml::tag::Attributes;
pub use xml::tag::StartTag;
pub use xml::text::RawText;
