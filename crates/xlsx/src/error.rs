//! The crate's one error type: what stops a read or a write. Every failure
//! has a stable code, says what was wrong and says what to do; the text is
//! built only when it is displayed. What a reader could read but did not keep
//! is a [`crate::Warning`], never an error.

use std::fmt;

/// The result of every fallible operation in this crate.
pub type Result<T, E = Error> = core::result::Result<T, E>;

/// Why reading or writing a workbook stopped, and where. One pointer wide, so
/// a `Result` costs the success path nothing; the details are allocated only
/// when a failure happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(Box<Details>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Details {
    kind: ErrorKind,
    part: Option<Box<str>>,
    offset: Option<u64>,
}

/// The failure itself, without its place: what callers match on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The byte source or sink failed.
    Io(std::io::ErrorKind),
    /// The ZIP container is malformed, or uses a feature no XLSX file needs.
    Zip(ZipFault),
    /// A part is not well-formed XML.
    Xml(XmlFault),
    /// A part is well-formed but breaks a rule of the file format.
    Format(FormatFault),
    /// The file, or the data to write, is larger than a [`crate::Limits`] field allows.
    Limit(Limit),
}

/// What is wrong with a ZIP container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipFault {
    /// The file ends before a record does, or has no end-of-central-directory record.
    Truncated,
    /// The archive spans disks, or needs ZIP64.
    Unsupported,
    /// An entry is encrypted or uses a compression method other than stored or deflate.
    Method,
    /// An entry name is unsafe as a part name, is not UTF-8, or names a part twice.
    Name,
    /// The central directory and a local header disagree, or records overlap.
    Header,
    /// A deflate stream is corrupt.
    Deflate,
    /// An entry's inflated bytes do not match its declared size or CRC-32.
    Checksum,
    /// A part the workbook needs is not in the package.
    MissingPart,
}

/// What is wrong with an XML part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlFault {
    /// Markup that is not well-formed.
    Syntax,
    /// The part ends inside markup or before its root element closes.
    Truncated,
    /// An end tag that does not close the open element.
    Mismatch,
    /// Text or a name that is not UTF-8.
    Encoding,
    /// An entity other than the five predefined ones, or an invalid character reference.
    Entity,
    /// A document type declaration, which no OOXML part may carry.
    Doctype,
}

/// What is wrong with the content of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatFault {
    /// The root element is not the one the part's role requires.
    Root,
    /// A cell or range reference that is not A1 notation inside the sheet.
    Reference,
    /// A numeric value or index that is not a finite number.
    Number,
    /// An attribute the reader needs is missing or invalid.
    Attribute,
    /// A relationship is missing, incomplete or points outside the package.
    Relationship,
    /// Rows or cells were given to a writer out of order.
    Order,
}

/// The limit a file or a write exceeded; each names a field of [`crate::Limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// `archive_entries_max`.
    ArchiveEntries,
    /// `entry_bytes_max`.
    EntryBytes,
    /// `total_bytes_max`.
    TotalBytes,
    /// `compression_ratio_max`.
    CompressionRatio,
    /// `xml_depth_max`.
    XmlDepth,
    /// `xml_token_bytes_max`.
    XmlTokenBytes,
    /// `sheets_max`.
    Sheets,
    /// `rows_max`.
    Rows,
    /// `columns_max`.
    Columns,
    /// `cells_max`.
    Cells,
    /// `shared_strings_max`.
    SharedStrings,
    /// `defined_names_max`.
    DefinedNames,
}

/// A stable code, what was wrong, and the hint: what to change, in user terms.
struct Description {
    code: &'static str,
    problem: &'static str,
    hint: &'static str,
}

const fn describe(code: &'static str, problem: &'static str, hint: &'static str) -> Description {
    Description {
        code,
        problem,
        hint,
    }
}

const SAVE_AGAIN: &str = "open the file in a spreadsheet application and save it again";
const RAISE_LIMIT: &str = "raise the limit if the file is trusted";

impl Error {
    /// What failed.
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.0.kind
    }

    /// The package part that was being read or written, such as `xl/worksheets/sheet1.xml`.
    #[must_use]
    pub fn part(&self) -> Option<&str> {
        self.0.part.as_deref()
    }

    /// The byte of the inflated part where reading stopped.
    #[must_use]
    pub fn offset(&self) -> Option<u64> {
        self.0.offset
    }

    /// The error's stable code, such as `xlsx-zip-checksum`: safe to match on and to log.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.0.kind.description().code
    }

    /// What to change so the call can succeed, in user terms.
    #[must_use]
    pub fn hint(&self) -> &'static str {
        self.0.kind.description().hint
    }

    /// The same failure, placed in `part` at `offset`, unless an inner reader placed it already.
    #[cold]
    #[must_use]
    pub(crate) fn within(mut self, part: &str, offset: u64) -> Self {
        if self.0.part.is_none() {
            self.0.part = Some(part.into());
            self.0.offset = Some(offset);
        }
        self
    }
}

impl ErrorKind {
    const fn description(self) -> Description {
        match self {
            Self::Io(_) => describe(
                "xlsx-io",
                "the byte source or sink failed",
                "check the file and retry",
            ),
            Self::Zip(fault) => fault.description(),
            Self::Xml(fault) => fault.description(),
            Self::Format(fault) => fault.description(),
            Self::Limit(limit) => {
                describe(limit.code(), "a resource limit was exceeded", RAISE_LIMIT)
            }
        }
    }
}

impl ZipFault {
    const fn description(self) -> Description {
        match self {
            Self::Truncated => describe(
                "xlsx-zip-truncated",
                "the file is not a complete ZIP archive",
                "download or export the workbook again",
            ),
            Self::Unsupported => describe(
                "xlsx-zip-unsupported",
                "the archive spans disks or needs ZIP64",
                SAVE_AGAIN,
            ),
            Self::Method => describe(
                "xlsx-zip-method",
                "an entry is encrypted or not deflated",
                "remove the password, then save as .xlsx",
            ),
            Self::Name => describe(
                "xlsx-zip-name",
                "an entry name is unsafe or duplicated",
                SAVE_AGAIN,
            ),
            Self::Header => describe(
                "xlsx-zip-header",
                "the archive's records disagree or overlap",
                SAVE_AGAIN,
            ),
            Self::Deflate => describe(
                "xlsx-zip-deflate",
                "a compressed part is corrupt",
                "download or export the workbook again",
            ),
            Self::Checksum => describe(
                "xlsx-zip-checksum",
                "a part does not match its declared size or CRC-32",
                "download or export the workbook again",
            ),
            Self::MissingPart => describe(
                "xlsx-part-missing",
                "the package lacks a part the workbook names",
                SAVE_AGAIN,
            ),
        }
    }
}

impl XmlFault {
    const fn description(self) -> Description {
        match self {
            Self::Syntax => describe(
                "xlsx-xml-syntax",
                "a part is not well-formed XML",
                SAVE_AGAIN,
            ),
            Self::Truncated => describe("xlsx-xml-truncated", "a part ends early", SAVE_AGAIN),
            Self::Mismatch => describe(
                "xlsx-xml-mismatch",
                "an end tag closes the wrong element",
                SAVE_AGAIN,
            ),
            Self::Encoding => describe("xlsx-xml-encoding", "a part is not UTF-8", SAVE_AGAIN),
            Self::Entity => describe(
                "xlsx-xml-entity",
                "a part uses an undefined entity or an invalid character reference",
                SAVE_AGAIN,
            ),
            Self::Doctype => describe(
                "xlsx-xml-doctype",
                "a part carries a document type declaration",
                "do not open this file: OOXML parts never declare one",
            ),
        }
    }
}

impl FormatFault {
    const fn description(self) -> Description {
        match self {
            Self::Root => describe(
                "xlsx-format-root",
                "a part has an unexpected root element",
                SAVE_AGAIN,
            ),
            Self::Reference => describe(
                "xlsx-format-reference",
                "a cell or range reference is invalid",
                SAVE_AGAIN,
            ),
            Self::Number => describe(
                "xlsx-format-number",
                "a numeric value or index is invalid",
                SAVE_AGAIN,
            ),
            Self::Attribute => describe(
                "xlsx-format-attribute",
                "a required attribute is missing or invalid",
                SAVE_AGAIN,
            ),
            Self::Relationship => describe(
                "xlsx-format-relationship",
                "a relationship is missing or leaves the package",
                SAVE_AGAIN,
            ),
            Self::Order => describe(
                "xlsx-write-order",
                "rows or cells were written out of order",
                "write rows top to bottom and cells left to right",
            ),
        }
    }
}

impl Limit {
    const fn code(self) -> &'static str {
        match self {
            Self::ArchiveEntries => "xlsx-limit-archive-entries",
            Self::EntryBytes => "xlsx-limit-entry-bytes",
            Self::TotalBytes => "xlsx-limit-total-bytes",
            Self::CompressionRatio => "xlsx-limit-compression-ratio",
            Self::XmlDepth => "xlsx-limit-xml-depth",
            Self::XmlTokenBytes => "xlsx-limit-xml-token-bytes",
            Self::Sheets => "xlsx-limit-sheets",
            Self::Rows => "xlsx-limit-rows",
            Self::Columns => "xlsx-limit-columns",
            Self::Cells => "xlsx-limit-cells",
            Self::SharedStrings => "xlsx-limit-shared-strings",
            Self::DefinedNames => "xlsx-limit-defined-names",
        }
    }
}

impl fmt::Display for Error {
    #[cold]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Description {
            code,
            problem,
            hint,
        } = self.0.kind.description();
        write!(formatter, "{code}: {problem}")?;
        if let ErrorKind::Io(kind) = self.0.kind {
            write!(formatter, " ({kind})")?;
        }
        if let Some(part) = self.part() {
            write!(formatter, " in {part}")?;
        }
        if let Some(offset) = self.0.offset {
            write!(formatter, " at byte {offset}")?;
        }
        write!(formatter, "; {hint}")
    }
}

impl std::error::Error for Error {}

impl From<ErrorKind> for Error {
    #[cold]
    fn from(kind: ErrorKind) -> Self {
        Self(Box::new(Details {
            kind,
            part: None,
            offset: None,
        }))
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        ErrorKind::Io(error.kind()).into()
    }
}

impl From<ZipFault> for Error {
    fn from(fault: ZipFault) -> Self {
        ErrorKind::Zip(fault).into()
    }
}

impl From<XmlFault> for Error {
    fn from(fault: XmlFault) -> Self {
        ErrorKind::Xml(fault).into()
    }
}

impl From<FormatFault> for Error {
    fn from(fault: FormatFault) -> Self {
        ErrorKind::Format(fault).into()
    }
}

impl From<Limit> for Error {
    fn from(limit: Limit) -> Self {
        ErrorKind::Limit(limit).into()
    }
}
