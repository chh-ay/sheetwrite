use std::collections::TryReserveError;
use std::fmt;

use sheetwrite_document::{BlockError, Problem, ProblemCode};
use sheetwrite_zip::{Excess, ZipFault};

pub type Result<T, E = Error> = std::result::Result<T, E>;

// One pointer wide, so a `Result` costs the success path nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(Box<Details>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Details {
    kind: ErrorKind,
    subject: Option<String>,
    place: Option<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    part: String,
    offset: Option<u64>,
}

#[expect(
    variant_size_differences,
    reason = "an `Error` keeps it in a box, so it is never moved around"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Io(std::io::ErrorKind),
    Zip(ZipFault),
    Xml(XmlFault),
    Package(PackageFault),
    Sheet(SheetFault),
    /// Only Excel's data model is damaged; the rest of the workbook can be read.
    Model(ModelFault),
    /// The file is fine, but the change can't be made in it.
    Change(ChangeFault),
    /// More inflated bytes than [`crate::Limits`] allows.
    TooLarge(Excess),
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
    /// An `.xls` file or a workbook with a password: both are OLE compound files.
    CompoundFile,
    /// It could leave the package, or mean different parts to different readers.
    PartName,
    MissingPart,
    Root,
    Relationship,
    TooManyRelationships,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetFault {
    Listing,
    SheetName,
    NoVisibleSheet,
    Address,
    RowOrder,
    Row,
    Column,
    Value,
    SharedString,
    LongText,
    Style,
    TooManyStyles,
    Formula,
    FilledTable,
    Name,
    Table,
    /// The writer lacks a part of the table, which would be lost without a word.
    UnwrittenTable,
    Link,
    LostCells,
    /// A change needs the cells that aren't written yet to be kept, and there is no room.
    TooLittleMemory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelFault {
    Archive,
    Compression,
    MissingFile,
    Layout,
    Packing,
    Rows,
    Dictionary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeFault {
    /// An array formula or a spill fills the cell.
    InsideArray,
    /// A chart sheet, or a sheet whose XML lists no cells.
    NoPlaceForCells,
    /// The workbook has a digital signature, which any change breaks.
    Signed,
}

impl Error {
    #[must_use]
    pub fn kind(&self) -> ErrorKind {
        self.0.kind
    }

    #[must_use]
    pub fn part(&self) -> Option<&str> {
        self.0.place.as_ref().map(|place| place.part.as_str())
    }

    #[must_use]
    pub fn offset(&self) -> Option<u64> {
        self.0.place.as_ref().and_then(|place| place.offset)
    }

    /// The message is the error as text; the code brings its hint.
    #[must_use]
    pub fn to_problem(&self) -> Problem {
        let (_, code) = self.0.kind.description();
        Problem::new(code, self.to_string())
    }

    #[cold]
    #[must_use]
    pub fn about(mut self, subject: String) -> Self {
        self.0.subject.get_or_insert(subject);
        self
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
    const fn description(self) -> (&'static str, ProblemCode) {
        match self {
            Self::Io(std::io::ErrorKind::FileTooLarge) => (
                "The workbook is too large for an .xlsx file",
                ProblemCode::TooLargeToSave,
            ),
            Self::Io(_) => (
                "The file could not be read or written",
                ProblemCode::FileAccess,
            ),
            Self::Zip(fault) => zip_description(fault),
            Self::Xml(fault) => (fault.description(), ProblemCode::InvalidWorkbook),
            Self::Package(fault) => fault.description(),
            Self::Sheet(fault) => (fault.description(), ProblemCode::InvalidWorkbook),
            Self::Model(fault) => (fault.description(), ProblemCode::InvalidWorkbook),
            Self::Change(fault) => fault.description(),
            Self::TooLarge(_) => (
                "The file is too large once it is unpacked",
                ProblemCode::FileTooLarge,
            ),
        }
    }
}

const UNSAFE_NAME: (&str, ProblemCode) = (
    "A part has an unsafe name or occurs twice",
    ProblemCode::InvalidWorkbook,
);

const fn zip_description(fault: ZipFault) -> (&'static str, ProblemCode) {
    match fault {
        ZipFault::NotAnArchive => ("This is not an .xlsx file", ProblemCode::NotAWorkbook),
        ZipFault::Truncated => ("The file ends early", ProblemCode::DamagedFile),
        ZipFault::Unsupported => (
            "The file needs ZIP64 or spans disks",
            ProblemCode::InvalidWorkbook,
        ),
        ZipFault::Method => (
            "A part is encrypted or compressed in an unknown way",
            ProblemCode::InvalidWorkbook,
        ),
        ZipFault::Name => UNSAFE_NAME,
        ZipFault::Header => (
            "The archive's records contradict each other",
            ProblemCode::DamagedFile,
        ),
        ZipFault::Deflate => ("A compressed part is corrupt", ProblemCode::DamagedFile),
        ZipFault::Size => (
            "A part does not have its declared size",
            ProblemCode::DamagedFile,
        ),
        ZipFault::Checksum => (
            "A part does not match its checksum",
            ProblemCode::DamagedFile,
        ),
    }
}

impl XmlFault {
    const fn description(self) -> &'static str {
        match self {
            Self::Syntax => "A part is not well-formed XML",
            Self::Truncated => "A part ends in the middle of its XML",
            Self::Mismatch => "An end tag closes the wrong element",
            Self::Encoding => "A part is not UTF-8",
            Self::Reference => "A part uses an unknown entity or a forbidden character",
            Self::Doctype => "A part declares a document type, which no workbook does",
            Self::Depth => "Elements are nested too deeply",
            Self::Attributes => "An element has too many attributes",
            Self::Length => "A tag or a text is too long",
        }
    }
}

impl PackageFault {
    const fn description(self) -> (&'static str, ProblemCode) {
        let sentence = match self {
            Self::CompoundFile => {
                return (
                    "This is an .xls file or a workbook with a password",
                    ProblemCode::OldOrLockedWorkbook,
                )
            }
            Self::PartName => return UNSAFE_NAME,
            Self::MissingPart => "A part the workbook needs is missing",
            Self::Root => "A part has an unexpected root element",
            Self::Relationship => "A relationship is incomplete, repeated or leaves the file",
            Self::TooManyRelationships => "A part refers to too many others",
        };
        (sentence, ProblemCode::InvalidWorkbook)
    }
}

impl ChangeFault {
    const fn description(self) -> (&'static str, ProblemCode) {
        match self {
            Self::InsideArray => (
                "A formula in another cell fills this one, so it can't change alone",
                ProblemCode::SplitsSpill,
            ),
            Self::NoPlaceForCells => (
                "This sheet has no cells, such as a chart sheet",
                ProblemCode::EditNotSupported,
            ),
            Self::Signed => (
                "The workbook has a digital signature, which a change would break",
                ProblemCode::EditNotSupported,
            ),
        }
    }
}

impl SheetFault {
    const fn description(self) -> &'static str {
        match self {
            Self::Listing => {
                "A sheet in the list has no name, no part or the part of another sheet"
            }
            Self::SheetName => "A sheet has a name that Excel refuses or that another sheet has",
            Self::NoVisibleSheet => "A workbook needs a sheet that isn't hidden",
            Self::Address => "A row or cell has an impossible address",
            Self::RowOrder => "The rows, or the cells of a row, are not in order",
            Self::Row => "The settings of a row are impossible",
            Self::Column => "The settings of a column are impossible",
            Self::Value => "A cell's number can't be read",
            Self::SharedString => "A cell refers to a text that doesn't exist",
            Self::LongText => "A cell has a text of more than 32,767 characters, Excel's limit",
            Self::Style => "A cell has a format that doesn't exist or can't be read",
            Self::TooManyStyles => "The workbook has more formats than Excel allows",
            Self::Formula => "A formula is incomplete or fills an area that starts elsewhere",
            Self::FilledTable => "A formula fills several cells of a table, which Excel refuses",
            Self::Name => "A name has no formula or belongs to a sheet that doesn't exist",
            Self::Table => "A table is incomplete, its columns don't fit, or its name is taken",
            Self::UnwrittenTable => "A table has something that can't be written yet",
            Self::Link => "A link to another workbook is incomplete",
            Self::TooLittleMemory => "There is too little memory to finish the file, because the workbook changed meanwhile",
            Self::LostCells => "The file would lack cells of a sheet, so it isn't finished",
        }
    }
}

impl ModelFault {
    const fn description(self) -> &'static str {
        match self {
            Self::Archive => "The data model's list of files is damaged",
            Self::Compression => "A compressed file of the data model is corrupt",
            Self::MissingFile => "The data model lacks a table, a column or a file",
            Self::Layout => "The data model describes a column in an impossible way",
            Self::Packing => "The data model packs a column in an unknown way",
            Self::Rows => "The packed rows of a column don't fit their description",
            Self::Dictionary => "The values of a column are damaged or lack one that a row names",
        }
    }
}

impl fmt::Display for Error {
    #[cold]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (fault, _) = self.0.kind.description();
        formatter.write_str(fault)?;
        match self.0.kind {
            ErrorKind::Io(kind) => write!(formatter, " ({kind})")?,
            ErrorKind::TooLarge(Excess { max, actual }) => {
                write!(formatter, " ({actual}, with a limit of {max})")?;
            }
            ErrorKind::Zip(_)
            | ErrorKind::Xml(_)
            | ErrorKind::Package(_)
            | ErrorKind::Sheet(_)
            | ErrorKind::Model(_)
            | ErrorKind::Change(_) => {}
        }

        if let Some(subject) = &self.0.subject {
            write!(formatter, " ({subject})")?;
        }

        if let Some(place) = &self.0.place {
            write!(formatter, " in {}", place.part)?;
            if let Some(offset) = place.offset {
                write!(formatter, " at byte {offset}")?;
            }
        }

        formatter.write_str(".")
    }
}

impl std::error::Error for Error {}

impl From<ErrorKind> for Error {
    #[cold]
    fn from(kind: ErrorKind) -> Self {
        Self(Box::new(Details {
            kind,
            subject: None,
            place: None,
        }))
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        ErrorKind::Io(error.kind()).into()
    }
}

impl From<sheetwrite_zip::Error> for Error {
    fn from(error: sheetwrite_zip::Error) -> Self {
        match error {
            sheetwrite_zip::Error::Io(kind) => ErrorKind::Io(kind),
            sheetwrite_zip::Error::Fault(fault) => ErrorKind::Zip(fault),
            sheetwrite_zip::Error::TooLarge(excess) => ErrorKind::TooLarge(excess),
        }
        .into()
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

impl From<ChangeFault> for Error {
    fn from(fault: ChangeFault) -> Self {
        ErrorKind::Change(fault).into()
    }
}

impl From<SheetFault> for Error {
    fn from(fault: SheetFault) -> Self {
        ErrorKind::Sheet(fault).into()
    }
}

impl From<ModelFault> for Error {
    fn from(fault: ModelFault) -> Self {
        ErrorKind::Model(fault).into()
    }
}

impl From<TryReserveError> for Error {
    fn from(_: TryReserveError) -> Self {
        ErrorKind::Io(std::io::ErrorKind::OutOfMemory).into()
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
