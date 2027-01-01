//! A workbook in a file of our own: a ZIP archive with the head of a document, the blocks of its
//! cells, and lists of objects. What may stand in a document is up to `sheetwrite_document`.

mod entry_name;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt;
use std::io::{Read, Seek};

use sheetwrite_document::{
    ArrivingCells, DocumentHead, OnDemandCode, Problem, ProblemCode, SheetCells,
};
use sheetwrite_zip::{Archive, Error, Limits, ZipFault};

use crate::convert::usize_from_u32;

pub use entry_name::EntryName;

/// Every workbook of Excel has it.
const EXCEL_CONTENT_TYPES: &[u8] = b"[Content_Types].xml";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Document,
    Xlsx,
    /// CSV, for example: its bytes don't say what it is.
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct ReadOptions {
    pub limits: Limits,
    /// Blank cells of the blocks count as well.
    pub cells_max: u32,
    pub on_demand_code: OnDemandCode,
}

/// All that a file says, and nothing of it is missing. No sheet has a cell yet.
#[derive(Debug)]
pub struct ReadDocument {
    pub head: DocumentHead,
    pub cells: Vec<SheetCells>,
}

/// Reads only the names in the archive. A file with both is a document, whatever else Excel
/// finds in it.
///
/// # Errors
///
/// An archive that is damaged or too large, such as half a download. It is no CSV file.
pub fn file_kind(file: impl Read + Seek, limits: &Limits) -> Result<FileKind, Box<Problem>> {
    let archive = match Archive::open(file, limits) {
        Ok(archive) => archive,
        Err(Error::Fault(ZipFault::NotAnArchive)) => return Ok(FileKind::Unknown),
        Err(error) => return Err(unreadable(error, None)),
    };
    let has = |name: &[u8]| archive.names().any(|own| own == name);
    Ok(if has(EntryName::Head.to_text().as_bytes()) {
        FileKind::Document
    } else if has(EXCEL_CONTENT_TYPES) {
        FileKind::Xlsx
    } else {
        FileKind::Unknown
    })
}

/// A file on its way in, one entry after the other, so that a page can show something between
/// them.
pub struct DocumentReader<F> {
    archive: Archive<F>,
    options: ReadOptions,
    /// The names of all entries, and how many of them were read.
    names: Vec<String>,
    read_count: usize,
    head: DocumentHead,
    cells: ArrivingCells,
    /// The lists of objects that were read.
    pieces: BTreeSet<u32>,
}

impl<F: Read + Seek> DocumentReader<F> {
    /// Reads the head.
    ///
    /// # Errors
    ///
    /// A file that is damaged or no document, and what is wrong in its head.
    pub fn open(file: F, options: ReadOptions) -> Result<Self, Box<Problem>> {
        let opened = Archive::open(file, &options.limits);
        let mut archive = opened.map_err(|error| unreadable(error, None))?;
        let raw_names = archive.names();
        let names: Vec<String> = raw_names
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect();

        let head_name = EntryName::Head.to_text();
        let Some(head_number) = names.iter().position(|name| *name == head_name) else {
            let message = "This file holds no Sheetwrite document.";
            return Err(problem(ProblemCode::NotAWorkbook, message));
        };
        let head_text = text_of(&mut archive, head_number, &head_name)?;
        let head = DocumentHead::from_json(&head_text, options.on_demand_code)?;
        let cells = ArrivingCells::of(&head, options.cells_max);

        Ok(Self {
            archive,
            options,
            names,
            read_count: 0,
            head,
            cells,
            pieces: BTreeSet::new(),
        })
    }

    /// Reads one more entry. Returns whether others are left.
    ///
    /// # Errors
    ///
    /// What is wrong in the entry, or that only a newer version knows it.
    pub fn read_next(&mut self) -> Result<bool, Box<Problem>> {
        let number = self.read_count;
        let Some(name) = self.names.get(number) else {
            return Ok(false);
        };
        let piece_count = self.head.object_pieces.unwrap_or(0);
        match EntryName::from_text(name) {
            Some(EntryName::Head) => {}
            Some(EntryName::Cells { sheet, block }) => {
                let listed = self.head.sheets.0.get(usize_from_u32(sheet));
                let first = listed.and_then(|own| own.cells.0.get(usize_from_u32(block)));
                let (Some(own), Some(&first_cell)) = (listed, first) else {
                    return Err(not_listed(name));
                };
                let bytes = bytes_of(&mut self.archive, number, name)?;
                self.cells.add(&own.sheet_id, first_cell, &bytes)?;
            }
            Some(EntryName::Objects(place)) if place < piece_count => {
                let text = text_of(&mut self.archive, number, name)?;
                let code = self.options.on_demand_code;
                self.head.add_objects(&text, place, code)?;
                self.pieces.insert(place);
            }
            Some(EntryName::Objects(_)) => return Err(not_listed(name)),
            None if self.head.optional.0.contains(name) => {}
            None => {
                let message = format!("The file has an entry \"{name}\" that isn't known here.");
                return Err(problem(ProblemCode::NewerDocument, message));
            }
        }

        self.read_count += 1;
        Ok(self.read_count < self.names.len())
    }

    /// Comes after the last entry.
    ///
    /// # Errors
    ///
    /// Cells or objects that the head lists and the file doesn't have, and what doesn't fit
    /// together.
    pub fn finish(self) -> Result<ReadDocument, Box<Problem>> {
        let mut places = 0..self.head.object_pieces.unwrap_or(0);
        if let Some(missing) = places.find(|place| !self.pieces.contains(place)) {
            let name = EntryName::Objects(missing).to_text();
            let message = format!("The entry \"{name}\" of the file is missing.");
            return Err(problem(ProblemCode::InvalidDocument, message));
        }
        self.head.check_objects()?;
        Ok(ReadDocument {
            head: self.head,
            cells: self.cells.finish()?,
        })
    }
}

impl<F> fmt::Debug for DocumentReader<F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DocumentReader")
            .field("entry_count", &self.names.len())
            .field("read_count", &self.read_count)
            .finish_non_exhaustive()
    }
}

fn text_of<F: Read + Seek>(
    archive: &mut Archive<F>,
    number: usize,
    name: &str,
) -> Result<String, Box<Problem>> {
    let bytes = bytes_of(archive, number, name)?;
    String::from_utf8(bytes).map_err(|_error| {
        let message = format!("The entry \"{name}\" of the file isn't text in UTF-8.");
        problem(ProblemCode::InvalidDocument, message)
    })
}

/// The limits hold what an entry can expand to, and the list grows only with what really comes.
fn bytes_of<F: Read + Seek>(
    archive: &mut Archive<F>,
    number: usize,
    name: &str,
) -> Result<Vec<u8>, Box<Problem>> {
    const CHUNK_BYTES: usize = 64 * 1024;

    let refused = |error| unreadable(error, Some(name));
    let mut entry = archive.entry(number).map_err(refused)?;
    let mut bytes = Vec::new();
    loop {
        let read_end = bytes.len();
        bytes.resize(read_end + CHUNK_BYTES, 0);
        let count = entry.read(&mut bytes[read_end..]).map_err(refused)?;
        bytes.truncate(read_end + count);
        if count == 0 {
            return Ok(bytes);
        }
    }
}

fn not_listed(name: &str) -> Box<Problem> {
    let message = format!("The file has an entry \"{name}\" that its head doesn't list.");
    problem(ProblemCode::InvalidDocument, message)
}

fn unreadable(error: Error, entry: Option<&str>) -> Box<Problem> {
    let (code, reason) = match error {
        Error::Io(_) => (ProblemCode::FileAccess, "can't be read"),
        Error::TooLarge(_) => (
            ProblemCode::FileTooLarge,
            "is too large once it is unpacked",
        ),
        Error::Fault(ZipFault::NotAnArchive) => {
            (ProblemCode::NotAWorkbook, "holds no Sheetwrite document")
        }
        Error::Fault(ZipFault::Unsupported | ZipFault::Method) => (
            ProblemCode::InvalidDocument,
            "is packed in a way that isn't known here",
        ),
        Error::Fault(
            ZipFault::Truncated
            | ZipFault::Name
            | ZipFault::Header
            | ZipFault::Deflate
            | ZipFault::Size
            | ZipFault::Checksum,
        ) => (ProblemCode::DamagedFile, "is damaged"),
    };
    let subject = entry.map_or_else(
        || "This file".to_owned(),
        |name| format!("The entry \"{name}\" of the file"),
    );
    problem(code, format!("{subject} {reason}."))
}

fn problem(code: ProblemCode, message: impl Into<String>) -> Box<Problem> {
    Box::new(Problem::new(code, message.into()))
}
