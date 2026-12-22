use std::fmt;

use sheetwrite_document::BlockError;

pub type Result<T, E = Error> = std::result::Result<T, E>;

// One pointer wide, so a `Result` costs the success path nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(Box<Details>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Details {
    kind: ErrorKind,
    place: Option<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    part: String,
    offset: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Io(std::io::ErrorKind),
    Zip(ZipFault),
    Xml(XmlFault),
    Package(PackageFault),
    Sheet(SheetFault),
    TooLarge(Excess),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipFault {
    NotAnArchive,
    /// An `.xls` file or a workbook with a password: both are OLE compound files.
    CompoundFile,
    Truncated,
    Unsupported,
    Method,
    Name,
    Header,
    Deflate,
    Size,
    Checksum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlFault {
    Syntax,
    Truncated,
    Mismatch,
    Encoding,
    Reference,
    Doctype,
    Depth,
    Attributes,
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFault {
    MissingPart,
    Root,
    Relationship,
    TooManyRelationships,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetFault {
    Listing,
    Address,
    RowOrder,
    Value,
    SharedString,
    Style,
    TooManyStyles,
    Formula,
    Name,
    Table,
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Excess {
    pub limit: Limit,
    pub max: u64,
    pub actual: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    InflatedBytes,
    CompressionRatio,
}

const SAVE_AGAIN: &str = "open the file in Excel and save it again";
const FETCH_AGAIN: &str = "the file is damaged, so download or export it again";
const RAISE_LIMIT: &str = "raise the limit if you trust the file";

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.0.kind
    }

    /// The part where it failed, such as `xl/workbook.xml`.
    #[must_use]
    pub fn part(&self) -> Option<&str> {
        self.0.place.as_ref().map(|place| place.part.as_str())
    }

    /// The byte of the inflated part where reading stopped.
    #[must_use]
    pub fn offset(&self) -> Option<u64> {
        self.0.place.as_ref().and_then(|place| place.offset)
    }

    #[cold]
    #[must_use]
    pub(crate) fn at(mut self, part: &str, offset: Option<u64>) -> Self {
        self.0.place.get_or_insert_with(|| Place {
            part: part.to_owned(),
            offset,
        });

        self
    }
}

impl ErrorKind {
    /// What was wrong, and what to do about it.
    const fn description(self) -> (&'static str, &'static str) {
        match self {
            Self::Io(std::io::ErrorKind::FileTooLarge) => (
                "the workbook is too large for an .xlsx file",
                "save fewer sheets or rows",
            ),
            Self::Io(_) => (
                "the file could not be read or written",
                "check that it exists and try again",
            ),
            Self::Zip(fault) => fault.description(),
            Self::Xml(fault) => (fault.description(), SAVE_AGAIN),
            Self::Package(fault) => (fault.description(), SAVE_AGAIN),
            Self::Sheet(fault) => (fault.description(), SAVE_AGAIN),
            Self::TooLarge(excess) => match excess.limit {
                Limit::InflatedBytes => ("the file is too large once it is unpacked", RAISE_LIMIT),
                Limit::CompressionRatio => (
                    "a part of the file is compressed too strongly, as in a ZIP bomb",
                    RAISE_LIMIT,
                ),
            },
        }
    }
}

impl ZipFault {
    const fn description(self) -> (&'static str, &'static str) {
        match self {
            Self::NotAnArchive => ("this is not an .xlsx file", "choose an .xlsx file"),
            Self::CompoundFile => (
                "this is an .xls file or a workbook with a password",
                "remove the password in Excel, or save it as .xlsx",
            ),
            Self::Truncated => ("the file ends early", FETCH_AGAIN),
            Self::Unsupported => ("the file needs ZIP64 or spans disks", SAVE_AGAIN),
            Self::Method => (
                "a part is encrypted or compressed in an unknown way",
                SAVE_AGAIN,
            ),
            Self::Name => ("a part has an unsafe name or occurs twice", SAVE_AGAIN),
            Self::Header => ("the archive's records contradict each other", FETCH_AGAIN),
            Self::Deflate => ("a compressed part is corrupt", FETCH_AGAIN),
            Self::Size => ("a part does not have its declared size", FETCH_AGAIN),
            Self::Checksum => ("a part does not match its checksum", FETCH_AGAIN),
        }
    }
}

impl XmlFault {
    const fn description(self) -> &'static str {
        match self {
            Self::Syntax => "a part is not well-formed XML",
            Self::Truncated => "a part ends in the middle of its XML",
            Self::Mismatch => "an end tag closes the wrong element",
            Self::Encoding => "a part is not UTF-8",
            Self::Reference => "a part uses an unknown entity or a forbidden character",
            Self::Doctype => "a part declares a document type, which no workbook does",
            Self::Depth => "elements are nested too deeply",
            Self::Attributes => "an element has too many attributes",
            Self::Length => "a tag or a text is too long",
        }
    }
}

impl PackageFault {
    const fn description(self) -> &'static str {
        match self {
            Self::MissingPart => "a part the workbook needs is missing",
            Self::Root => "a part has an unexpected root element",
            Self::Relationship => "a relationship is incomplete, repeated or leaves the file",
            Self::TooManyRelationships => "a part refers to too many others",
        }
    }
}

impl SheetFault {
    const fn description(self) -> &'static str {
        match self {
            Self::Listing => {
                "a sheet in the list has no name, no part or the part of another sheet"
            }
            Self::Address => "a row or cell has an impossible address",
            Self::RowOrder => "the rows are not in order",
            Self::Value => "a cell's number can't be read",
            Self::SharedString => "a cell refers to a text that doesn't exist",
            Self::Style => "a cell has a format that doesn't exist or can't be read",
            Self::TooManyStyles => "the workbook has more formats than Excel allows",
            Self::Formula => "a formula is incomplete or fills an area that starts elsewhere",
            Self::Name => "a name has no formula or belongs to a sheet that doesn't exist",
            Self::Table => "a table is incomplete, its columns don't fit, or its name is taken",
            Self::Link => "a link to another workbook is incomplete",
        }
    }
}

impl fmt::Display for Error {
    #[cold]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (problem, advice) = self.0.kind.description();
        formatter.write_str(problem)?;
        match self.0.kind {
            ErrorKind::Io(kind) => write!(formatter, " ({kind})")?,
            ErrorKind::TooLarge(Excess { max, actual, .. }) => {
                write!(formatter, " ({actual}, with a limit of {max})")?;
            }
            ErrorKind::Zip(_) | ErrorKind::Xml(_) | ErrorKind::Package(_) | ErrorKind::Sheet(_) => {
            }
        }

        if let Some(place) = &self.0.place {
            write!(formatter, " in {}", place.part)?;
            if let Some(offset) = place.offset {
                write!(formatter, " at byte {offset}")?;
            }
        }

        write!(formatter, "; {advice}")
    }
}

impl std::error::Error for Error {}

impl From<ErrorKind> for Error {
    #[cold]
    fn from(kind: ErrorKind) -> Self {
        Self(Box::new(Details { kind, place: None }))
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

impl From<PackageFault> for Error {
    fn from(fault: PackageFault) -> Self {
        ErrorKind::Package(fault).into()
    }
}

impl From<SheetFault> for Error {
    fn from(fault: SheetFault) -> Self {
        ErrorKind::Sheet(fault).into()
    }
}

/// The blocks have a fixed size and hold only what they accept, so only memory can run out.
impl From<BlockError> for Error {
    fn from(_: BlockError) -> Self {
        ErrorKind::Io(std::io::ErrorKind::OutOfMemory).into()
    }
}

impl From<Excess> for Error {
    fn from(excess: Excess) -> Self {
        ErrorKind::TooLarge(excess).into()
    }
}
