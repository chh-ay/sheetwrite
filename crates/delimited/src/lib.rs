//! CSV, TSV and other delimited text, read and written as a stream.
//!
//! The crate knows bytes, characters, fields and records. It knows nothing
//! of cells, types or JavaScript: the engine and the query steps each turn
//! fields into their own values through [`RecordSink`].

mod dialect;
mod encoding;
mod problem;
mod reader;
mod scanner;
mod windows_1252;
mod writer;

pub use dialect::is_delimiter;
pub use dialect::DelimiterSource;
pub use encoding::Encoding;
pub use encoding::EncodingSource;
pub use problem::Limit;
pub use problem::Limits;
pub use problem::Occurrences;
pub use problem::Place;
pub use problem::ProblemKind;
pub use problem::Problems;
pub use problem::ReadError;
pub use reader::read_text;
pub use reader::Dialect;
pub use reader::FileSink;
pub use reader::ReadOptions;
pub use reader::Reader;
pub use reader::Sample;
pub use reader::SeparatorLine;
pub use scanner::Field;
pub use scanner::QuotedBreak;
pub use scanner::RecordSink;
pub use writer::ByteOrderMark;
pub use writer::LineEnd;
pub use writer::Quotes;
pub use writer::WriteOptions;
pub use writer::Writer;

#[cfg(test)]
mod tests;
