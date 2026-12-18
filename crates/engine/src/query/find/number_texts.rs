//! The text of each number of a sheet, written once for a Find session.
//!
//! A search compares a number by its text, which costs more to write than to
//! compare. While the find bar is open the host builds these texts a chunk
//! at a time between frames ([`CellStore::find_texts_build`]); a search
//! reads a built number's text from here and writes any other one as
//! before. Any change to what cells hold (a new value revision) drops them,
//! and the host builds them again.

use super::formats::{with_find_formats, FindFormats, FormattedText};
use super::*;
use crate::cells::{values_revision, CellStorage};
use crate::convert::u32_from_usize;
use std::cell::RefCell;

/// A sheet whose number texts would pass this many bytes keeps none: a
/// search writes each number's text as it compares it.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// The cells a formatted number counts as in a build's budget: formatting
/// one takes about this many times as long as writing a number's own text.
const FORMATTED_CELL_COST: usize = 16;
/// Bytes each row keeps besides its text: its length and its [`char_mask`].
const ROW_BYTES: usize = 3;
/// [`char_mask`]'s bits for `-` and `.`; the digits take bits 0 to 9.
const MINUS_BIT: u16 = 1 << 10;
const POINT_BIT: u16 = 1 << 11;

/// The characters a number's text holds, one bit each: a digit's own
/// bit, [`MINUS_BIT`] and [`POINT_BIT`]. A text holds a needle only when
/// it holds each of the needle's characters, so a search tests the masks
/// before it compares texts, and a one-character needle tests them alone.
/// Other bytes set no bit: a finite number's text has none.
pub(super) fn char_mask(text: &[u8]) -> u16 {
    text.iter().fold(0, |mask, &byte| {
        mask | match byte {
            b'0'..=b'9' => 1 << (byte - b'0'),
            b'-' => MINUS_BIT,
            b'.' => POINT_BIT,
            _ => 0,
        }
    })
}

/// Rows a row's text offset is counted from: each block of this many rows
/// keeps the offset of its first row's text.
const BLOCK_ROWS: usize = 64;
/// A row's length when its text is not kept: a cell that is no literal
/// number, or one in a run with edits or calculated values, which a search
/// reads from the cell itself. A number's text is never empty.
const NOT_KEPT: usize = 0;

thread_local! {
    /// The number texts of the sheet the find bar searches.
    static NUMBER_TEXTS: RefCell<Option<NumberTexts>> = const { RefCell::new(None) };
}

/// The number texts of one sheet, built column by column.
pub(super) struct NumberTexts {
    /// The store's address, and the sheet.
    store: usize,
    sheet: SheetHandle,
    /// The value revision the texts were read at.
    revision: u64,
    /// The generation of the number formats they were written in, 0
    /// without any ([`FindFormats::generation`]).
    formats: u64,
    /// Each column's texts, `None` before it is built or for a column
    /// without a number.
    columns: Vec<Option<ColumnTexts>>,
    /// The columns in the order they are built: those whose own number
    /// format shows a formatted text first, as a search writes those texts
    /// slowest. Set by the first build.
    order: Vec<usize>,
    /// How many columns at the start of `order` have their own formats.
    formatted_columns: usize,
    /// The place in `order` of the column being built, and its next row.
    next: (usize, usize),
    /// The column being built.
    building: ColumnTexts,
    /// Text bytes kept so far.
    bytes: usize,
    /// Whether the texts passed [`MAX_TEXT_BYTES`] and none are kept.
    skipped: bool,
}

/// A reader of one column's texts at rising rows: it keeps the next row
/// and its text's offset, so rows read in order count no others.
pub(super) struct TextWalk<'c> {
    column: &'c ColumnTexts,
    row: usize,
    offset: usize,
}

impl<'c> TextWalk<'c> {
    /// The kept text of `row`, at or after the last row read; `None` when
    /// it keeps none.
    #[inline]
    pub(super) fn text(&mut self, row: usize) -> Option<&'c [u8]> {
        let column = self.column;
        if row != self.row {
            let block_start = row - row.rem_euclid(BLOCK_ROWS);
            self.offset = if self.row >= block_start {
                self.offset + column.kept_bytes(self.row..row)
            } else {
                usize_from_u32(column.block_starts[row.div_euclid(BLOCK_ROWS)])
                    + column.kept_bytes(block_start..row)
            };
        }
        let length = usize::from(column.lengths[row]);
        let start = self.offset;
        self.row = row + 1;
        self.offset += length;
        (length != NOT_KEPT).then(|| &column.text[start..start + length])
    }
}

/// One column's number texts.
pub(super) struct ColumnTexts {
    /// Each row's text length, [`NOT_KEPT`] for a row that keeps none.
    lengths: Vec<u8>,
    /// Each row's [`char_mask`], 0 for a row that keeps none.
    masks: Vec<u16>,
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
            masks: Vec::new(),
            block_starts: Vec::new(),
            text: Vec::new(),
            any_number: false,
        }
    }

    /// The text bytes of `rows`; a row that keeps none has length 0.
    fn kept_bytes(&self, rows: Range<usize>) -> usize {
        self.lengths[rows]
            .iter()
            .map(|&length| usize::from(length))
            .sum()
    }

    /// The texts of `rows`, row by row; a row that keeps none gives an
    /// empty text.
    pub(super) fn texts(&self, rows: Range<usize>) -> impl Iterator<Item = &[u8]> {
        let mut offset = self.walk(rows.start).offset;
        self.lengths[rows].iter().map(move |&length| {
            let start = offset;
            offset += usize::from(length);
            &self.text[start..offset]
        })
    }

    /// The [`char_mask`] of each row of `rows`.
    pub(super) fn masks(&self, rows: Range<usize>) -> &[u16] {
        &self.masks[rows]
    }

    /// A reader of this column's texts from `row` on.
    pub(super) fn walk(&self, row: usize) -> TextWalk<'_> {
        let block_start = row - row.rem_euclid(BLOCK_ROWS);
        let offset = usize_from_u32(self.block_starts[row.div_euclid(BLOCK_ROWS)])
            + self.kept_bytes(block_start..row);
        TextWalk {
            column: self,
            row,
            offset,
        }
    }

    /// The bytes [`NumberTexts::push_text`] counted for the rows so far.
    const fn counted_bytes(&self) -> usize {
        self.lengths.len() * ROW_BYTES + self.text.len()
    }

    /// Adds the next row's text, `None` when it keeps none.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a number's text is at most a few dozen bytes"
    )]
    fn push(&mut self, text: Option<&[u8]>) {
        if self.lengths.len().is_multiple_of(BLOCK_ROWS) {
            self.block_starts.push(u32_from_usize(self.text.len()));
        }
        let Some(bytes) = text else {
            self.lengths.push(0);
            self.masks.push(0);
            return;
        };
        self.lengths.push(bytes.len() as u8);
        self.masks.push(char_mask(bytes));
        self.text.extend_from_slice(bytes);
        self.any_number = true;
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Starts building the number texts of `sheet` for Find, dropping any
    /// others; [`Self::find_texts_build`] builds them.
    #[wasm_bindgen(js_name = findTextsStart)]
    pub fn find_texts_start(&self, sheet: u32) {
        let handle = SheetHandle::from_raw(sheet);
        let formats = formats_generation(self, handle);
        NUMBER_TEXTS.set(Some(NumberTexts::new(self, handle, formats)));
    }

    /// Builds the next `cells` cells' number texts. Returns whether the
    /// sheet's texts are built (or skipped, past their byte ceiling); a
    /// change to what cells hold starts them again.
    #[wasm_bindgen(js_name = findTextsBuild)]
    pub fn find_texts_build(&self, cells: usize) -> bool {
        let session_sheet =
            NUMBER_TEXTS.with_borrow(|session| session.as_ref().map(|texts| texts.sheet));
        let Some(sheet) = session_sheet else {
            return true;
        };
        with_find_formats(self, sheet, |formats| {
            NUMBER_TEXTS.with_borrow_mut(|session| {
                session
                    .as_mut()
                    .is_none_or(|texts| texts.build_current(self, cells, formats))
            })
        })
    }

    /// Drops the number texts and the formats, as the find bar closes.
    #[wasm_bindgen(js_name = findTextsEnd)]
    pub fn find_texts_end(&self) {
        NUMBER_TEXTS.set(None);
        formats::clear_find_formats();
    }
}

/// Text bytes the built number texts hold, so a test can tell built texts
/// from skipped ones.
#[cfg(test)]
pub(super) fn built_text_bytes() -> usize {
    NUMBER_TEXTS.with_borrow(|session| {
        session.as_ref().map_or(0, |texts| {
            texts
                .columns
                .iter()
                .flatten()
                .map(|column| column.text.len())
                .sum()
        })
    })
}

/// The generation of the number formats the host sent for `sheet` of
/// `store`, 0 when it sent none.
fn formats_generation(store: &CellStore, sheet: SheetHandle) -> u64 {
    with_find_formats(store, sheet, |formats| {
        formats.map_or(0, FindFormats::generation)
    })
}

impl NumberTexts {
    /// No texts yet of `sheet` of `store`, at the value revision now, in
    /// the number formats of generation `formats`.
    fn new(store: &CellStore, sheet: SheetHandle, formats: u64) -> Self {
        let (columns, rows) = store
            .sheets
            .get(sheet.index())
            .map_or((0, 0), |data| (data.cells.n_cols(), data.cells.row_count()));
        // Every cell keeps at least its row bytes.
        let skipped = columns.saturating_mul(rows).saturating_mul(ROW_BYTES) > MAX_TEXT_BYTES;
        let built = if skipped { 0 } else { columns };
        Self {
            store: std::ptr::from_ref(store).addr(),
            sheet,
            revision: values_revision(),
            formats,
            columns: (0..built).map(|_| None).collect(),
            order: Vec::new(),
            formatted_columns: 0,
            next: (0, 0),
            building: ColumnTexts::new(),
            bytes: 0,
            skipped,
        }
    }

    /// [`Self::build`], after starting over when what the cells hold or
    /// their number formats changed since the texts were begun.
    fn build_current(
        &mut self,
        store: &CellStore,
        budget: usize,
        formats: Option<&FindFormats>,
    ) -> bool {
        self.start_over_when_stale(store, formats);
        self.build(store, budget, formats)
    }

    fn start_over_when_stale(&mut self, store: &CellStore, formats: Option<&FindFormats>) {
        let generation = formats.map_or(0, FindFormats::generation);
        if self.revision != values_revision() || self.formats != generation {
            *self = Self::new(store, self.sheet, generation);
        }
    }

    /// Sets the order columns are built in, once: [`Self::order`].
    fn order_columns(&mut self, formats: Option<&FindFormats>) {
        if !self.order.is_empty() {
            return;
        }
        let shows = |column: usize| formats.is_some_and(|table| table.column_shows(column));
        let columns = 0..self.columns.len();
        self.order
            .extend(columns.clone().filter(|&column| shows(column)));
        self.formatted_columns = self.order.len();
        self.order.extend(columns.filter(|&column| !shows(column)));
    }

    /// Builds every column whose own format shows a formatted text, up to
    /// the last one `needed` holds: a search that would format each of their
    /// numbers writes their texts once instead, and the searches after it
    /// read them.
    fn build_formatted(
        &mut self,
        store: &CellStore,
        formats: &FindFormats,
        needed: impl Fn(usize) -> bool,
    ) {
        self.start_over_when_stale(store, Some(formats));
        self.order_columns(Some(formats));
        let rows = store
            .sheets
            .get(self.sheet.index())
            .map_or(0, |data| data.cells.row_count());
        if rows == 0 {
            return;
        }
        while !self.skipped
            && self.order[self.next.0.min(self.formatted_columns)..self.formatted_columns]
                .iter()
                .any(|&column| needed(column))
        {
            let left = (rows - self.next.1).saturating_mul(FORMATTED_CELL_COST);
            self.build(store, left, Some(formats));
        }
    }

    /// Builds up to `budget` more cells, a number in a number format of
    /// `formats` as the text it shows; whether every column is built.
    fn build(&mut self, store: &CellStore, budget: usize, formats: Option<&FindFormats>) -> bool {
        if self.skipped {
            return true;
        }
        let Some(data) = store.sheets.get(self.sheet.index()) else {
            return true;
        };
        let rows = data.cells.row_count();
        self.order_columns(formats);
        let mut left = budget;
        while self.next.0 < self.order.len() && left > 0 {
            let (place, start) = self.next;
            let column = self.order[place];
            // A formatted column's cells count as many: formatting a number
            // takes far longer than writing its own text.
            let cost = if place < self.formatted_columns {
                FORMATTED_CELL_COST
            } else {
                1
            };
            let end = (start + left.div_ceil(cost)).min(rows);
            self.build_rows((data, formats), column, start..end);
            left = left.saturating_sub((end - start) * cost);
            if self.bytes > MAX_TEXT_BYTES {
                self.skipped = true;
                self.columns.clear();
                self.building = ColumnTexts::new();
                return true;
            }
            self.next = if end == rows {
                (place + 1, 0)
            } else {
                (place, end)
            };
            if end == rows {
                self.finish_column(column);
            }
        }
        self.next.0 >= self.order.len()
    }

    /// Keeps the built texts of `column` when it holds a number. A column
    /// without one keeps nothing, so its bytes leave room for the columns
    /// after it.
    fn finish_column(&mut self, column: usize) {
        let built = std::mem::replace(&mut self.building, ColumnTexts::new());
        if built.any_number {
            self.columns[column] = Some(built);
        } else {
            self.bytes -= built.counted_bytes();
        }
    }

    /// Writes the texts of `rows` of `column` into the column being built.
    fn build_rows(
        &mut self,
        (data, formats): (&SheetData, Option<&FindFormats>),
        column: usize,
        rows: Range<usize>,
    ) {
        let base = column * data.cells.row_count();
        let mut start = base + rows.start;
        let end = base + rows.end;
        while start < end {
            let run = data.cells.run(start, end);
            let literal = match data.cells.dense_column(column) {
                Some(dense) => Some((dense.raw_slices(), base)),
                None => run.clean_sources().map(|sources| (sources, run.start)),
            };
            let formatted = formats
                .filter(|table| table.column_may_format(column))
                .map(|table| ShownIn {
                    formats: table,
                    cells: &data.cells,
                    column,
                });
            self.push_run(literal, run.start..run.end, formatted);
            start = run.end;
        }
    }

    /// Adds the texts of the cells at `indices`, one run, from `literal`:
    /// the run's kind bytes and payloads from the given index on, when its
    /// cells are plain sources. Cells past its slices are empty. With
    /// `formatted`, a number whose cell has a number format keeps the text
    /// it shows.
    fn push_run(
        &mut self,
        literal: Option<(RawCells<'_>, usize)>,
        indices: Range<usize>,
        formatted: Option<ShownIn<'_>>,
    ) {
        if let Some(shown) = formatted {
            find_formatted_run_family(self, literal, indices, &shown);
            return;
        }
        for index in indices {
            self.push_number(literal_number(literal, index));
        }
    }

    /// Adds the next row's text: `number`'s, when the row is a literal
    /// number. A search compares only a finite number by its bytes.
    fn push_number(&mut self, number: Option<f64>) {
        let written = number.filter(|value| value.is_finite()).map(NumberText::of);
        self.push_text(written.as_ref().map(|text| text.as_str().as_bytes()));
    }

    /// Adds the next row's text, `None` when it keeps none. A text longer
    /// than a row's length byte is not kept: a search writes it again.
    fn push_text(&mut self, text: Option<&[u8]>) {
        let bytes = text.filter(|bytes| u8::try_from(bytes.len()).is_ok());
        self.bytes += ROW_BYTES + bytes.map_or(0, <[u8]>::len);
        self.building.push(bytes);
    }
}

/// The number at `index` of `literal`, a run's kind bytes and payloads from
/// the given index on, when the cell there is a literal number.
fn literal_number(literal: Option<(RawCells<'_>, usize)>, index: usize) -> Option<f64> {
    literal.and_then(|(sources, first)| {
        let raw = *sources.kinds.get(index - first)?;
        (raw == KIND_NUMBER).then(|| payload_num(sources.payloads[index - first]))
    })
}

/// [`NumberTexts::push_run`] for a column whose numbers may show a number
/// format: such a number keeps the text it shows. The text family's code:
/// formats are set only while that family is resident.
#[inline(never)]
fn find_formatted_run_family(
    texts: &mut NumberTexts,
    literal: Option<(RawCells<'_>, usize)>,
    indices: Range<usize>,
    shown: &ShownIn<'_>,
) {
    for index in indices {
        let number = literal_number(literal, index);
        let style = shown.cells.style_at(index);
        match number.filter(|_| shown.formats.formatted(style, shown.column)) {
            // A `#`-filled date keeps no text; a search reads it again.
            Some(value) => match shown.formats.text(value, style, shown.column) {
                Some(FormattedText::Shown(text)) => texts.push_text(Some(text.as_bytes())),
                Some(FormattedText::Filled) | None => texts.push_text(None),
            },
            None => texts.push_number(number),
        }
    }
}

/// Where a column's numbers in a number format are written as they show:
/// the formats, the cells whose styles they read, and the column.
struct ShownIn<'a> {
    formats: &'a FindFormats,
    cells: &'a CellStorage,
    column: usize,
}

/// Before a search of `sheet` of `store`: when the find session is writing
/// that sheet's texts, finishes those of the columns whose own format shows
/// a formatted text, up to the last one `needed` holds
/// ([`NumberTexts::build_formatted`]).
pub(super) fn build_formatted_columns(
    store: &CellStore,
    sheet: SheetHandle,
    formats: &FindFormats,
    needed: impl Fn(usize) -> bool,
) {
    NUMBER_TEXTS.with_borrow_mut(|session| {
        if let Some(texts) = session
            .as_mut()
            .filter(|texts| texts.store == std::ptr::from_ref(store).addr() && texts.sheet == sheet)
        {
            texts.build_formatted(store, formats, needed);
        }
    });
}

/// Calls `read` with the built number texts of `sheet` of `store`, when the
/// texts are those of what the cells hold now.
pub(super) fn with_number_texts<R>(
    store: &CellStore,
    sheet: SheetHandle,
    formats: u64,
    read: impl FnOnce(Option<&NumberTexts>) -> R,
) -> R {
    NUMBER_TEXTS.with_borrow(|session| {
        let current = session.as_ref().filter(|texts| {
            texts.store == std::ptr::from_ref(store).addr()
                && texts.sheet == sheet
                && texts.revision == values_revision()
                && texts.formats == formats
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
