//! The text of each number of a sheet, written once for a Find session.
//!
//! A search compares a number by its text, which costs more to write than to
//! compare. While the find bar is open the host builds these texts a chunk
//! at a time between frames ([`CellStore::find_texts_build`]); a search
//! reads a built number's text from here and writes any other one as
//! before. Any change to what cells hold (a new value revision) drops them,
//! and the host builds them again.

use super::*;
use crate::cells::values_revision;
use crate::convert::u32_from_usize;
use std::cell::RefCell;

/// A sheet whose number texts would pass this many bytes keeps none: a
/// search writes each number's text as it compares it.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// Rows a row's text offset is counted from: each block of this many rows
/// keeps the offset of its first row's text.
const BLOCK_ROWS: usize = 64;
/// A row's length when its text is not kept: a cell that is no literal
/// number, or one in a run with edits or calculated values, which a search
/// reads as before.
pub(super) const NOT_KEPT: u8 = u8::MAX;

thread_local! {
    /// The number texts of the sheet the find bar searches.
    static NUMBER_TEXTS: RefCell<Option<NumberTexts>> = const { RefCell::new(None) };
}

/// The number texts of one sheet, built column by column.
pub(super) struct NumberTexts {
    /// The store's address, and the sheet.
    store: usize,
    sheet: usize,
    /// The value revision the texts were read at.
    revision: u64,
    /// Each column's texts, `None` before it is built or for a column
    /// without a number.
    columns: Vec<Option<ColumnTexts>>,
    /// The column being built, and the next row of it.
    next: (usize, usize),
    /// The column being built.
    building: ColumnTexts,
    /// Text bytes kept so far.
    bytes: usize,
    /// Whether the texts passed [`MAX_TEXT_BYTES`] and none are kept.
    skipped: bool,
}

/// Where [`ColumnTexts::text`] last read: none yet, or a row and the
/// offset of its text.
#[derive(Clone, Copy)]
pub(super) enum TextCursor {
    Start,
    At { row: usize, offset: usize },
}

/// One column's number texts.
pub(super) struct ColumnTexts {
    /// Each row's text length, or [`NOT_KEPT`].
    lengths: Vec<u8>,
    /// The offset in `text` of each block's first row.
    block_starts: Vec<u32>,
    text: Vec<u8>,
    /// Whether any row keeps a text.
    any_number: bool,
}

impl ColumnTexts {
    const fn new() -> Self {
        Self {
            lengths: Vec::new(),
            block_starts: Vec::new(),
            text: Vec::new(),
            any_number: false,
        }
    }

    /// The text bytes of `rows`, which a row that keeps none adds nothing to.
    fn kept_bytes(&self, rows: Range<usize>) -> usize {
        self.lengths[rows]
            .iter()
            .filter(|&&length| length != NOT_KEPT)
            .map(|&length| usize::from(length))
            .sum()
    }

    /// The kept text of `row`, `None` when it keeps none. `cursor` holds
    /// the last row read and its text's offset, so rows read in order
    /// count only the rows between them.
    pub(super) fn text(&self, row: usize, cursor: &mut TextCursor) -> Option<&[u8]> {
        let length = *self.lengths.get(row)?;
        let block_start = row - row.rem_euclid(BLOCK_ROWS);
        let offset = match *cursor {
            TextCursor::At { row: last, offset } if last >= block_start && last <= row => {
                offset + self.kept_bytes(last..row)
            }
            TextCursor::At { .. } | TextCursor::Start => {
                let start = usize_from_u32(self.block_starts[row.div_euclid(BLOCK_ROWS)]);
                start + self.kept_bytes(block_start..row)
            }
        };
        *cursor = TextCursor::At { row, offset };
        if length == NOT_KEPT {
            return None;
        }
        Some(&self.text[offset..offset + usize::from(length)])
    }

    /// Adds the next row's text, `None` when it keeps none.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a number's text is at most a few dozen bytes, under NOT_KEPT"
    )]
    fn push(&mut self, text: Option<&[u8]>) {
        if self.lengths.len().is_multiple_of(BLOCK_ROWS) {
            self.block_starts.push(u32_from_usize(self.text.len()));
        }
        let Some(bytes) = text else {
            self.lengths.push(NOT_KEPT);
            return;
        };
        self.lengths.push(bytes.len() as u8);
        self.text.extend_from_slice(bytes);
        self.any_number = true;
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Starts building the number texts of `sheet` for Find, dropping any
    /// others; [`Self::find_texts_build`] builds them.
    #[wasm_bindgen(js_name = findTextsStart)]
    pub fn find_texts_start(&self, sheet: usize) {
        NUMBER_TEXTS.set(Some(NumberTexts::new(self, sheet)));
    }

    /// Builds the next `cells` cells' number texts. Returns whether the
    /// sheet's texts are built (or skipped, past their byte ceiling); a
    /// change to what cells hold starts them again.
    #[wasm_bindgen(js_name = findTextsBuild)]
    pub fn find_texts_build(&self, cells: usize) -> bool {
        NUMBER_TEXTS.with_borrow_mut(|session| {
            let Some(texts) = session.as_mut() else {
                return true;
            };
            if texts.revision != values_revision() {
                *texts = NumberTexts::new(self, texts.sheet);
            }
            texts.build(self, cells)
        })
    }

    /// Drops the number texts, as the find bar closes.
    #[wasm_bindgen(js_name = findTextsEnd)]
    pub fn find_texts_end(&self) {
        NUMBER_TEXTS.set(None);
    }

    /// Bytes the number texts hold now: `[text bytes, row bytes, skipped]`.
    #[wasm_bindgen(js_name = findTextsStats)]
    pub fn find_texts_stats(&self) -> Vec<u32> {
        NUMBER_TEXTS.with_borrow(|session| {
            session.as_ref().map_or_else(Vec::new, |texts| {
                let rows: usize = texts
                    .columns
                    .iter()
                    .flatten()
                    .map(|column| column.lengths.len() + 4 * column.block_starts.len())
                    .sum();
                vec![
                    u32_from_usize(texts.bytes),
                    u32_from_usize(rows),
                    u32::from(texts.skipped),
                ]
            })
        })
    }
}

impl NumberTexts {
    /// No texts yet of `sheet` of `store`, at the value revision now.
    fn new(store: &CellStore, sheet: usize) -> Self {
        let (columns, rows) = store
            .sheets
            .get(sheet)
            .map_or((0, 0), |data| (data.cells.n_cols(), data.cells.row_count()));
        // Every cell keeps at least its length byte.
        let skipped = columns.saturating_mul(rows) > MAX_TEXT_BYTES;
        let built = if skipped { 0 } else { columns };
        Self {
            store: std::ptr::from_ref(store).addr(),
            sheet,
            revision: values_revision(),
            columns: (0..built).map(|_| None).collect(),
            next: (0, 0),
            building: ColumnTexts::new(),
            bytes: 0,
            skipped,
        }
    }

    /// Builds up to `budget` more cells; whether every column is built.
    fn build(&mut self, store: &CellStore, budget: usize) -> bool {
        if self.skipped {
            return true;
        }
        let Some(data) = store.sheets.get(self.sheet) else {
            return true;
        };
        let rows = data.cells.row_count();
        let mut left = budget;
        while self.next.0 < self.columns.len() && left > 0 {
            let (column, start) = self.next;
            let end = (start + left).min(rows);
            self.build_rows(data, column, start..end);
            left -= end - start;
            if self.bytes > MAX_TEXT_BYTES {
                self.skipped = true;
                self.columns.clear();
                self.building = ColumnTexts::new();
                return true;
            }
            self.next = if end == rows {
                (column + 1, 0)
            } else {
                (column, end)
            };
            if end == rows {
                let built = std::mem::replace(&mut self.building, ColumnTexts::new());
                self.columns[column] = built.any_number.then_some(built);
            }
        }
        self.next.0 >= self.columns.len()
    }

    /// Writes the texts of `rows` of `column` into the column being built.
    fn build_rows(&mut self, data: &SheetData, column: usize, rows: Range<usize>) {
        let base = column * data.cells.row_count();
        let mut start = base + rows.start;
        let end = base + rows.end;
        while start < end {
            let run = data.cells.run(start, end);
            let literal = match data.cells.dense_column(column) {
                Some(dense) => Some((dense.raw_slices(), base)),
                None => run.clean_sources().map(|sources| (sources, run.start)),
            };
            self.push_run(literal, run.start..run.end);
            start = run.end;
        }
    }

    /// Adds the texts of the cells at `indices`, one run, from `literal`:
    /// the run's kind bytes and payloads from the given index on, when its
    /// cells are plain sources. Cells past its slices are empty.
    fn push_run(&mut self, literal: Option<(RawCells<'_>, usize)>, indices: Range<usize>) {
        for index in indices {
            let number = literal.and_then(|(sources, first)| {
                let raw = *sources.kinds.get(index - first)?;
                (raw == KIND_NUMBER).then(|| payload_num(sources.payloads[index - first]))
            });
            self.push_number(number);
        }
    }

    /// Adds the next row's text: `number`'s, when the row is a literal
    /// number. A search compares only a finite number by its bytes.
    fn push_number(&mut self, number: Option<f64>) {
        let written = number.filter(|value| value.is_finite()).map(NumberText::of);
        let bytes = written.as_ref().map(|text| text.as_str().as_bytes());
        self.bytes += 1 + bytes.map_or(0, <[u8]>::len);
        self.building.push(bytes);
    }
}

/// Calls `read` with the built number texts of `sheet` of `store`, when the
/// texts are those of what the cells hold now.
pub(super) fn with_number_texts<R>(
    store: &CellStore,
    sheet: usize,
    read: impl FnOnce(Option<&NumberTexts>) -> R,
) -> R {
    NUMBER_TEXTS.with_borrow(|session| {
        let current = session.as_ref().filter(|texts| {
            texts.store == std::ptr::from_ref(store).addr()
                && texts.sheet == sheet
                && texts.revision == values_revision()
                && !texts.skipped
        });
        read(current)
    })
}

impl NumberTexts {
    /// The built texts of `column`, when it is built and holds a number.
    pub(super) fn column(&self, column: usize) -> Option<&ColumnTexts> {
        self.columns.get(column)?.as_ref()
    }
}
