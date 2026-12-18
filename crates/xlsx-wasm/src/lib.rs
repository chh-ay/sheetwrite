//! The XLSX reader as a WebAssembly module of its own, which `@sheetwrite/xlsx`
//! loads only on its module read path. Experimental: nothing calls it unless
//! that path is switched on.
//!
//! The host reads the ZIP directory and hands over one part's compressed
//! bytes at a time; the module inflates and reads them. A worksheet's rows
//! and cells cross back in flat batches ([`WorksheetBatches`]), and the
//! shared strings table as one text with the end of each string
//! ([`read_shared_strings`]). Every rule that needs the rest of the workbook
//! (styles, the date system, shared formulas) stays with the host.

mod convert;
mod sheet;
mod strings;

pub use sheet::WorksheetBatches;
pub use strings::read_shared_strings;
pub use strings::StringTable;

use sheetwrite_xlsx::{CellAddress, EntryReader, Error, Inflation, Limits, StoredEntry};
use wasm_bindgen::prelude::wasm_bindgen;

/// Positions in the limits a host passes, as `u32`s in this order.
const LIMIT_ENTRY_BYTES: usize = 0;
const LIMIT_XML_DEPTH: usize = 1;
const LIMIT_XML_ATTRIBUTES: usize = 2;
const LIMIT_XML_TEXT_BYTES: usize = 3;
const LIMIT_XML_ELEMENTS: usize = 4;
const LIMIT_SHARED_STRINGS: usize = 5;

/// Positions in the entry fields a host passes: the ZIP method (0 or 8),
/// the CRC-32 and the inflated size, as its directory gives them.
const ENTRY_METHOD: usize = 0;
const ENTRY_CRC32: usize = 1;
const ENTRY_INFLATED_BYTES: usize = 2;
const METHOD_DEFLATED: u32 = 8;

/// A part's inflated bytes, read from compressed bytes the module owns.
type PartInput = EntryReader<Box<[u8]>, Inflation>;

/// Why a read stopped: the reader's stable error code, such as
/// `xlsx-zip-checksum` or `xlsx-limit-xml-depth`, which the host maps to its
/// own errors.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ReadFailure {
    code: &'static str,
    message: &'static str,
    cell: Option<CellAddress>,
    input: Option<String>,
}

#[wasm_bindgen]
impl ReadFailure {
    /// The stable code of the failure.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn code(&self) -> String {
        self.code.to_owned()
    }

    /// What was wrong, in one clause.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn message(&self) -> String {
        self.message.to_owned()
    }

    /// The row of the cell being read when a worksheet broke a rule.
    #[wasm_bindgen(getter, js_name = cellRow)]
    #[must_use]
    pub fn cell_row(&self) -> Option<u32> {
        self.cell.map(|cell| cell.row)
    }

    /// The column of that cell.
    #[wasm_bindgen(getter, js_name = cellColumn)]
    #[must_use]
    pub fn cell_column(&self) -> Option<u32> {
        self.cell.map(|cell| cell.column)
    }

    /// The text that broke the rule, such as an unreadable reference.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn input(&self) -> Option<String> {
        self.input.clone()
    }
}

impl From<Error> for ReadFailure {
    fn from(error: Error) -> Self {
        Self {
            code: error.code(),
            message: error.message(),
            cell: error.cell(),
            input: error.input().map(str::to_owned),
        }
    }
}

/// The reader's limits from the host's: the markup limits and the shared
/// strings count. Rows, columns and cells are the host's to count, as it
/// counts them for the whole workbook, so the reader's are left open.
fn reader_limits(host: &[u32]) -> Limits {
    let at = |index: usize, default: u32| host.get(index).copied().unwrap_or(default);
    let defaults = Limits::DEFAULT;
    Limits {
        entry_bytes_max: u64::from(at(LIMIT_ENTRY_BYTES, u32::MAX)),
        xml_depth_max: at(LIMIT_XML_DEPTH, defaults.xml_depth_max),
        xml_attributes_max: at(LIMIT_XML_ATTRIBUTES, defaults.xml_attributes_max),
        xml_text_bytes_max: u64::from(at(LIMIT_XML_TEXT_BYTES, u32::MAX)),
        xml_elements_max: u64::from(at(LIMIT_XML_ELEMENTS, u32::MAX)),
        shared_strings_max: at(LIMIT_SHARED_STRINGS, defaults.shared_strings_max),
        rows_max: u32::MAX,
        columns_max: u32::MAX,
        cells_max: u64::MAX,
        ..defaults
    }
}

/// The UTF-16 code units of `text`: the length of the JavaScript string of it.
fn utf16_units(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    }
}

/// The inflated bytes of the part whose compressed bytes are `data`, as the
/// host's ZIP directory describes them in `entry`.
fn part_input(data: Box<[u8]>, entry: &[u32]) -> PartInput {
    let field = |index: usize| entry.get(index).copied().unwrap_or(0);
    let stored = StoredEntry {
        deflated: field(ENTRY_METHOD) == METHOD_DEFLATED,
        crc32: field(ENTRY_CRC32),
        inflated_bytes: u64::from(field(ENTRY_INFLATED_BYTES)),
    };
    EntryReader::stored(data, stored)
}
