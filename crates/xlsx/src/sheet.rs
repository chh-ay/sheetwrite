//! What a worksheet's data is to this crate: rows and cells, in file order,
//! and the two traits everything that holds or wants them implements.
//!
//! [`SheetSource`] is pulled and [`SheetSink`] is pushed. The reader is a
//! source and the writer is a sink, so a file is copied with neither holding
//! a sheet; a cell store or a document type implements the same two traits
//! to load from a file and to save to one.

pub(crate) mod reader;
pub(crate) mod writer;

use crate::error::Result;
use crate::reference::{CellAddress, CellRange};

/// A `<row>`: its place and the attributes Excel keeps on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Zero-based row index.
    pub index: u32,
    /// The row's style index (`s`), which applies to its cells without one when `custom_format`.
    pub style: Option<u32>,
    /// The row's height in points (`ht`); set by the user when `custom_height`.
    pub height: Option<f64>,
    /// Whether `height` was set by the user and not by the row's content.
    pub custom_height: bool,
    /// Whether `style` applies to the row.
    pub custom_format: bool,
    /// Whether the row is hidden.
    pub hidden: bool,
    /// Whether the outline group below or above the row is collapsed.
    pub collapsed: bool,
    /// The row's outline level, 0 to 7.
    pub outline_level: u8,
}

assert_size!(Row, 40);

impl Row {
    /// The row at `index` with no attribute set.
    #[must_use]
    pub const fn plain(index: u32) -> Self {
        Self {
            index,
            style: None,
            height: None,
            custom_height: false,
            custom_format: false,
            hidden: false,
            collapsed: false,
            outline_level: 0,
        }
    }
}

/// A `<c>`: one cell, borrowed from the reader or the store that reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell<'a> {
    /// Where the cell is.
    pub address: CellAddress,
    /// The cell's own style index (`s`). Without one, the row's or the column's applies.
    pub style: Option<u32>,
    /// The cell's value; for a formula cell, the result the file saved.
    pub value: Value<'a>,
    /// The cell's formula, if it has one.
    pub formula: Option<Formula<'a>>,
    /// The cell metadata record (`cm`), counted from 1; 0 without one. Excel
    /// marks a dynamic array formula with it.
    pub cell_metadata: u32,
    /// The value metadata record (`vm`), counted from 1; 0 without one. Excel
    /// names a rich value with it, such as the reason of a `#SPILL!`.
    pub value_metadata: u32,
}

assert_size!(Cell<'_>, wasm32: 80, native: 96);

/// A cell's value as the file types it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    /// No value: a cell that only carries a style or a formula not yet calculated.
    Blank,
    /// A number; a date is a number whose style has a date format.
    Number(f64),
    /// `TRUE` or `FALSE`.
    Boolean(bool),
    /// The index of an entry of the shared strings table.
    SharedString(u32),
    /// Text held in the cell itself, with the runs of rich text joined.
    InlineString(&'a str),
    /// The text a formula returned.
    Text(&'a str),
    /// An error value, such as `#N/A`.
    Error(&'a str),
    /// An ISO 8601 date (`t="d"`), as written; its serial depends on the workbook's date system.
    Date(&'a str),
}

assert_size!(Value<'_>, wasm32: 16, native: 24);

/// A cell's `<f>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Formula<'a> {
    /// The formula without its leading `=`, in the file's spelling. Empty for
    /// a cell that takes a shared formula from its group's first cell.
    pub text: &'a str,
    /// How the formula applies to cells.
    pub kind: FormulaKind,
    /// The cells an array or a shared formula covers (`ref`).
    pub range: Option<CellRange>,
    /// Whether Excel calculates the formula always (`ca`), as it does a
    /// volatile one, a circular one and every formula that reads one.
    pub always: bool,
}

/// How a formula applies to cells (`t` of `<f>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaKind {
    /// One cell's own formula.
    Normal,
    /// An array formula: dynamic, or entered with Ctrl+Shift+Enter over its range.
    Array,
    /// A formula shared by a group of cells; the group's index (`si`). The
    /// first cell holds the text, and each other cell the same formula moved to it.
    Shared(u32),
    /// A What-If data table.
    DataTable,
    /// A type this crate does not know; the text is kept.
    Unknown,
}

/// One step of a sheet's data, in file order. A sink matches on it, so a new
/// kind of event is a compile error in every sink until each one handles it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetEvent<'a> {
    /// The range the file says its cells lie in (`dimension`), before the
    /// first row. A hint to size a store with: files may omit it or get it wrong.
    Dimension(CellRange),
    /// A row starts. A row without attributes and without cells may be left out.
    Row(Row),
    /// A cell of the row that started last.
    Cell(Cell<'a>),
}

assert_size!(SheetEvent<'_>, wasm32: 80, native: 96);

/// Takes a sheet's rows and cells, top to bottom and left to right.
pub trait SheetSink {
    /// The next event. Its borrowed text is valid only during the call. A
    /// row event is optional before the row's cells unless it has attributes.
    fn event(&mut self, event: &SheetEvent<'_>) -> Result<()>;
}

/// Gives a sheet's rows and cells, top to bottom and left to right.
pub trait SheetSource {
    /// The next event, or `None` after the last. The event borrows from the
    /// source until the next call.
    fn next_event(&mut self) -> Result<Option<SheetEvent<'_>>>;

    /// Sends every remaining event to `sink`.
    fn copy_to<S: SheetSink>(&mut self, sink: &mut S) -> Result<()>
    where
        Self: Sized,
    {
        while let Some(event) = self.next_event()? {
            sink.event(&event)?;
        }
        Ok(())
    }
}
