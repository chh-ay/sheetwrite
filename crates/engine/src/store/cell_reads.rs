//! What a cell read returns across the boundary: one cell's value and style,
//! one cell's style alone, or a batch of cells with their text stored once.

use super::CellStore;
use crate::sheet_handle::SheetHandle;
use crate::types::KIND_EMPTY;

impl CellStore {
    #[must_use]
    pub fn cell_style_id(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return 0;
        };
        if !data.cells.contains_cell(row, column) || !data.cells.is_loaded(row, column) {
            return 0;
        }
        data.cells.style_at(data.cells.index(row, column))
    }
}

/// Result of a single-cell read.
#[derive(Debug)]
pub struct CellOut {
    pub(super) kind: u8,
    pub(super) num: f64,
    pub(super) string: Option<String>,
    pub(super) style: u32,
}

impl CellOut {
    pub(crate) const fn empty() -> Self {
        Self {
            kind: KIND_EMPTY,
            num: 0.0,
            string: None,
            style: 0,
        }
    }
}

impl CellOut {
    #[must_use]
    pub const fn kind(&self) -> u8 {
        self.kind
    }

    #[must_use]
    pub const fn num(&self) -> f64 {
        self.num
    }

    #[must_use]
    pub fn string(&self) -> Option<String> {
        self.string.clone()
    }

    #[must_use]
    pub const fn style(&self) -> u32 {
        self.style
    }
}

/// Resolved values of a sparse coordinate batch, one entry per requested cell.
///
/// Every list holds one entry per cell, in the requested order. Text is stored
/// once: `text_index` names the cell's entry in `strings`, or `-1` when the cell
/// has no text, exactly like [`CellOut::string`] reports it.
pub struct CellSnapshot {
    pub(super) kinds: Vec<u8>,
    pub(super) numbers: Vec<f64>,
    pub(super) styles: Vec<u32>,
    pub(super) text_index: Vec<i32>,
    pub(super) strings: Vec<String>,
}

/// A summary: the lists hold one entry per requested cell.
impl std::fmt::Debug for CellSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CellSnapshot")
            .field("cells", &self.kinds.len())
            .field("strings", &self.strings.len())
            .finish_non_exhaustive()
    }
}

impl CellSnapshot {
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        self.kinds.clone()
    }

    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        self.numbers.clone()
    }

    #[must_use]
    pub fn styles(&self) -> Vec<u32> {
        self.styles.clone()
    }

    #[must_use]
    pub fn text_index(&self) -> Vec<i32> {
        self.text_index.clone()
    }

    #[must_use]
    pub fn strings(&self) -> Vec<String> {
        self.strings.clone()
    }
}
