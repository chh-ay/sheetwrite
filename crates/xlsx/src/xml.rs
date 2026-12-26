//! The part of XML workbooks use, read as a stream of tokens. Written by hand because most of an
//! import is spent here.

pub(crate) mod distinct_texts;
pub(crate) mod escaped_text;
pub(crate) mod file_words;
pub(crate) mod number;
pub(crate) mod reader;
pub(crate) mod spreadsheet;
pub(crate) mod tag;
pub(crate) mod text;
pub(crate) mod writer;

pub(crate) const XML_DECLARATION: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}
