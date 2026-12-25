use sheetwrite_base::Area;
use sheetwrite_document::{
    BlockCell, BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource,
};

use super::CellStore;
use crate::cells::{payload_num, payload_str_id};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::types::{
    string_from_pool_ref, FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING,
};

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

    /// `None` when one of the cells isn't loaded, or without memory for them.
    pub(super) fn shown_block(&self, sheet: SheetHandle, area: Area) -> Option<CellBlock> {
        let (first, last) = (area.first(), area.last());
        let size = BlockSize::new(
            last.row.index() - first.row.index() + 1,
            last.col.index() - first.col.index() + 1,
        )?;
        let mut block = CellBlockBuilder::new(size, BlockParts::Content).ok()?;
        for row in 0..size.rows.get() {
            for column in 0..size.columns.get() {
                let at = (first.row.index() + row, first.col.index() + column);
                let shown =
                    self.shown_value(sheet.raw(), usize_from_u32(at.0), usize_from_u32(at.1));
                let source = match shown {
                    BlockCell::Blank => CellSource::Blank,
                    BlockCell::Number(number) => CellSource::Number(number),
                    BlockCell::Bool(is_true) => CellSource::Bool(is_true),
                    BlockCell::Text(text) => CellSource::Text(block.add_text(text).ok()?),
                    BlockCell::Error(error) => CellSource::Error(error),
                    BlockCell::Formula(_) | BlockCell::NotLoaded => return None,
                };
                block.set_content(CellOffset { row, column }, source).ok()?;
            }
        }

        Some(block.finish())
    }

    /// [`Self::get_cell`] gives an error as its text, as JavaScript reads it; here the two are told
    /// apart.
    #[must_use]
    pub fn shown_value(&self, sheet: u32, row: usize, column: usize) -> BlockCell<'_> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return BlockCell::Blank;
        };
        if !data.cells.contains_cell(row, column) {
            return BlockCell::Blank;
        }
        if !data.cells.is_loaded(row, column) {
            return BlockCell::NotLoaded;
        }

        let (kind, payload) = data.resolved_cell(row, column, &self.formula_slots);
        match kind {
            KIND_NUMBER => BlockCell::Number(payload_num(payload)),
            KIND_BOOL => BlockCell::Bool(payload_num(payload) != 0.0),
            KIND_STRING => {
                let text = string_from_pool_ref(&self.strings, payload_str_id(payload));
                BlockCell::Text(text.unwrap_or_default())
            }
            KIND_ERROR => BlockCell::Error(FormulaError::from_calculated_or_value_error(payload)),
            _ => BlockCell::Blank,
        }
    }
}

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

/// Every list holds one entry per cell, in the requested order. Text is stored once: `text_index`
/// names the cell's entry in `strings`, or `-1` when it has no text.
pub struct CellSnapshot {
    pub(super) kinds: Vec<u8>,
    pub(super) numbers: Vec<f64>,
    pub(super) styles: Vec<u32>,
    pub(super) text_index: Vec<i32>,
    pub(super) strings: Vec<String>,
}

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
