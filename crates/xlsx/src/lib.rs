//! Reads and writes Excel workbooks (`.xlsx`).
//!
//! So far this is the container: a ZIP archive of parts, the relationships between the parts, and
//! the XML inside them. What the parts say about sheets and cells is not read yet.
//!
//! - [`PackageReader`] opens a file and streams its parts, as bytes or as XML.
//! - [`PackageWriter`] writes parts one after another and adds what the format needs around them.
//! - [`Limits`] bounds what a hostile file can cost; [`Error`] says what stopped a read or write.

mod convert;
mod error;
mod input;
mod limits;
mod package;
mod part_name;
#[cfg(test)]
mod tests;
mod xml;
mod zip;

pub use error::Error;
pub use error::ErrorKind;
pub use error::Excess;
pub use error::Limit;
pub use error::PackageFault;
pub use error::Result;
pub use error::XmlFault;
pub use error::ZipFault;
pub use input::Input;
pub use limits::Limits;
pub use package::relationships::Relationship;
pub use package::relationships::Target;
pub use package::PackageReader;
pub use package::PackageWriter;
pub use xml::reader::Token;
pub use xml::reader::XmlReader;
pub use xml::tag::Attribute;
pub use xml::tag::Attributes;
pub use xml::tag::StartTag;
pub use xml::text::RawText;
pub use zip::reader::PartReader;
