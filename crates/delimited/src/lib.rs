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

pub use dialect::{is_delimiter, DelimiterSource};
pub use encoding::{Encoding, EncodingSource};
pub use problem::{Limit, Limits, Occurrences, Place, ProblemKind, Problems, ReadError};
pub use reader::{read_text, Dialect, FileSink, ReadOptions, Reader, Sample, SeparatorLine};
pub use scanner::{Field, QuotedBreak, RecordSink};
pub use writer::{ByteOrderMark, LineEnd, Quotes, WriteOptions, Writer};

#[cfg(test)]
mod tests;
