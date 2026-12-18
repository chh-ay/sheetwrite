//! The names the file format fixes: namespaces, relationship types, content
//! types and the parts this crate writes.

/// The spreadsheet namespace, as written; a reader also accepts Strict OOXML's.
pub(crate) const MAIN_NAMESPACE: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(crate) const MAIN_NAMESPACES: &[&[u8]] = &[
    MAIN_NAMESPACE.as_bytes(),
    b"http://purl.oclc.org/ooxml/spreadsheetml/main",
];

/// The namespace of `.rels` parts.
pub(crate) const PACKAGE_RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships";
pub(crate) const CONTENT_TYPES_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/package/2006/content-types";

/// The prefix of office document relationship types and of `r:` attributes,
/// as written and in Strict OOXML.
pub(crate) const RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) const STRICT_RELATIONSHIPS: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships";

pub(crate) const WORKBOOK_PART: &str = "xl/workbook.xml";
pub(crate) const SHARED_STRINGS_PART: &str = "xl/sharedStrings.xml";

pub(crate) const WORKBOOK_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
pub(crate) const WORKSHEET_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
pub(crate) const SHARED_STRINGS_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";
pub(crate) const STYLES_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
pub(crate) const THEME_CONTENT: &str = "application/vnd.openxmlformats-officedocument.theme+xml";

pub(crate) const XML_DECLARATION: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
