//! Bounds on what one file may make the reader or writer do.

/// The resource limits of one read or write. The defaults are those of the
/// TypeScript reader this crate replaces, so both accept the same files.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Entries in the ZIP archive.
    pub archive_entries_max: u32,
    /// Inflated bytes of one entry.
    pub entry_bytes_max: u64,
    /// Inflated bytes of all entries together, as the archive declares them.
    pub total_bytes_max: u64,
    /// Inflated bytes per compressed byte of one entry.
    pub compression_ratio_max: f64,
    /// Nested open elements in one XML part.
    pub xml_depth_max: u32,
    /// Attributes of one element.
    pub xml_attributes_max: u32,
    /// UTF-8 bytes of the text directly inside one element, references
    /// resolved, and of one attribute value.
    pub xml_text_bytes_max: u64,
    /// Elements of one part a reader that builds the part would hold at once.
    /// The rows of a worksheet and the items of the shared strings are let go
    /// once read, so a part of any length passes as long as what surrounds
    /// them, plus one of them, stays below.
    pub xml_elements_max: u64,
    /// Worksheets in the workbook.
    pub sheets_max: u32,
    /// Rows in one sheet.
    pub rows_max: u32,
    /// Columns in one sheet.
    pub columns_max: u32,
    /// Cells one sheet reader reports.
    pub cells_max: u64,
    /// Entries in the shared strings table.
    pub shared_strings_max: u32,
    /// Defined names in the workbook.
    pub defined_names_max: u32,
}

impl Limits {
    /// The defaults: Excel's sheet dimensions, and bounds that stop a hostile archive.
    pub const DEFAULT: Self = Self {
        archive_entries_max: 1_024,
        entry_bytes_max: 256 * 1024 * 1024,
        total_bytes_max: 512 * 1024 * 1024,
        compression_ratio_max: 100.0,
        xml_depth_max: 64,
        xml_attributes_max: 128,
        xml_text_bytes_max: 16 * 1024 * 1024,
        xml_elements_max: 2_000_000,
        sheets_max: 256,
        rows_max: 1_048_576,
        columns_max: 16_384,
        cells_max: 4_194_304,
        shared_strings_max: 1_000_000,
        defined_names_max: 65_536,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}
