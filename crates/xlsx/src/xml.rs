//! The part of XML workbooks use, read as a stream of tokens. Written by hand because most of an
//! import is spent here.

pub(crate) mod kept_element;
pub(crate) mod reader;
pub(crate) mod tag;
pub(crate) mod text;
pub(crate) mod writer;

pub(crate) const XML_DECLARATION: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Of the attributes that name a link of their part, such as `r:id`.
pub(crate) const OFFICE_RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}
