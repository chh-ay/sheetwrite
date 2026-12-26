//! The text of each number of a sheet, written once for a Find session. A number's text costs more
//! to write than to compare, so while the find bar is open the host builds these texts a chunk at a
//! time between frames ([`FindSession::build_texts`]). A search writes the text of any number that
//! isn't built. A new value revision drops the texts, and the host builds them again.

use super::formats::{formats_of, FindFormats, FormattedText};
use super::*;
use crate::convert::u32_from_usize;
use crate::sheet::cells::values_revision;
use crate::sheet::cells::CellStorage;

/// A sheet whose number texts would pass this many bytes keeps none: a search writes each number's
/// text as it compares it.
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;
/// Formatting a number takes about this many times as long as writing its own text, so it counts as
/// so many cells in a build's budget.
const FORMATTED_CELL_COST: usize = 16;
/// Each row keeps its length and its [`char_mask`] besides its text.
const ROW_BYTES: usize = 3;
/// The digits take bits 0 to 9 of a [`char_mask`].
const MINUS_BIT: u16 = 1 << 10;
const POINT_BIT: u16 = 1 << 11;

/// Each character of a number's text has one bit: a digit's own, [`MINUS_BIT`] and [`POINT_BIT`]. A
/// text holds a needle only when it holds each of its characters, so a search tests the masks
/// before it compares texts, and a one-character needle tests them alone.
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

/// Each block of this many rows keeps the offset of its first row's text.
const BLOCK_ROWS: usize = 64;
/// The text of a cell that is no literal number, or of one in a run with edits or calculated
/// values, is not kept: a search reads the cell itself. A number's text is never empty.
const NOT_KEPT: usize = 0;

pub(super) struct NumberTexts {
    sheet: SheetHandle,
    /// The texts were read at this value revision.
    revision: u64,
    /// This is [`FindFormats::generation`] of the number formats the texts were written in, 0
    /// without any.
    formats: u64,
    /// A column has `None` before it is built and when it has no number.
    columns: Vec<Option<ColumnTexts>>,
    /// Columns whose own number format shows a formatted text are built first, as a search writes
    /// those texts slowest. The first build sets this.
    order: Vec<usize>,
    /// This many columns at the start of `order` have their own formats.
    formatted_columns: usize,
    /// This is the place in `order` of the column being built, and its next row.
    next: (usize, usize),
    building: ColumnTexts,
    bytes: usize,
    /// The texts passed [`MAX_TEXT_BYTES`] and none are kept.
    skipped: bool,
}

/// This keeps the next row and its text's offset, so rows read in rising order count no others.
pub(super) struct TextWalk<'c> {
    column: &'c ColumnTexts,
    row: usize,
    offset: usize,
}

impl<'c> TextWalk<'c> {
    /// `row` is at or after the last row read. Returns `None` when it keeps no text.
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

pub(super) struct ColumnTexts {
    /// The length is [`NOT_KEPT`] for a row that keeps no text.
    lengths: Vec<u8>,
    /// The [`char_mask`] is 0 for a row that keeps no text.
    masks: Vec<u16>,
    /// This is the offset in `text` of each block's first row.
    block_starts: Vec<u32>,
    text: Vec<u8>,
    any_number: bool,
    /// A finite number keeps no text, so its length and mask rule nothing out: a search has to read
    /// the cell.
    lacks_a_number: bool,
}

impl ColumnTexts {
    const fn new() -> Self {
        Self {
            lengths: Vec::new(),
            masks: Vec::new(),
            block_starts: Vec::new(),
            text: Vec::new(),
            any_number: false,
            lacks_a_number: false,
        }
    }

    /// A search can then compare the texts alone.
    pub(super) const fn holds_every_number(&self) -> bool {
        !self.lacks_a_number
    }

    /// A row that keeps no text has length 0.
    fn kept_bytes(&self, rows: Range<usize>) -> usize {
        self.lengths[rows]
            .iter()
            .map(|&length| usize::from(length))
            .sum()
    }

    /// A row that keeps no text gives an empty one.
    pub(super) fn texts(&self, rows: Range<usize>) -> impl Iterator<Item = &[u8]> {
        let mut offset = self.walk(rows.start).offset;
        self.lengths[rows].iter().map(move |&length| {
            let start = offset;
            offset += usize::from(length);
            &self.text[start..offset]
        })
    }

    pub(super) fn masks(&self, rows: Range<usize>) -> &[u16] {
        &self.masks[rows]
    }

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

    /// [`NumberTexts::push_text`] counted these bytes for the rows so far.
    const fn counted_bytes(&self) -> usize {
        self.lengths.len() * ROW_BYTES + self.text.len()
    }

    /// `None` stands for a row that keeps no text.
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

impl FindSession {
    pub fn start_texts(&mut self, store: &CellStore, sheet: u32) {
        let handle = SheetHandle::from_raw(sheet);
        let generation = formats_of(&self.formats, handle).map_or(0, FindFormats::generation);
        self.texts = Some(NumberTexts::new(store, handle, generation));
    }

    pub fn build_texts(&mut self, store: &CellStore, cells: usize) -> bool {
        let Some(texts) = &mut self.texts else {
            return true;
        };

        let formats = formats_of(&self.formats, texts.sheet);
        texts.build_current(store, cells, formats)
    }

    pub fn end(&mut self) {
        self.texts = None;
        self.formats = Vec::new();
    }

    /// A test tells built texts from skipped ones by this.
    #[cfg(test)]
    pub(super) fn built_text_bytes(&self) -> usize {
        self.texts.as_ref().map_or(0, |texts| {
            texts
                .columns
                .iter()
                .flatten()
                .map(|column| column.text.len())
                .sum()
        })
    }
}

/// Returns `None` when the texts are of another sheet.
pub(super) fn texts_of(
    texts: &mut Option<NumberTexts>,
    sheet: SheetHandle,
) -> Option<&mut NumberTexts> {
    texts.as_mut().filter(|kept| kept.sheet == sheet)
}

impl NumberTexts {
    /// The texts are those at the value revision now, in the number formats of generation
    /// `formats`.
    fn new(store: &CellStore, sheet: SheetHandle, formats: u64) -> Self {
        let (columns, rows) = store
            .sheets
            .get(sheet.index())
            .map_or((0, 0), |data| (data.cells.n_cols(), data.cells.row_count()));
        // Every cell keeps at least its row bytes.
        let skipped = columns.saturating_mul(rows).saturating_mul(ROW_BYTES) > MAX_TEXT_BYTES;
        let built = if skipped { 0 } else { columns };
        Self {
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

    /// This starts over when what the cells hold or their number formats changed since the texts
    /// were begun.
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

    /// This stops at the last such column that `needed` holds. A search that would format each of
    /// their numbers writes their texts once instead, and the searches after it read them.
    pub(super) fn build_formatted(
        &mut self,
        store: &CellStore,
        formats: &FindFormats,
        needed: impl Fn(usize) -> bool,
    ) {
        self.start_over_when_stale(store, Some(formats));
        self.order_columns(Some(formats));
        // The search that needs the texts has found the sheet.
        let rows = store.sheets[self.sheet].cells.row_count();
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

    /// A number in a number format of `formats` gets the text it shows. Returns whether every
    /// column is built.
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
            // Formatting a number takes far longer than writing its own text, so its cell counts as
            // many.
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

    /// A column without a number keeps nothing, so its bytes leave room for the columns after it.
    fn finish_column(&mut self, column: usize) {
        let built = std::mem::replace(&mut self.building, ColumnTexts::new());
        if built.any_number {
            self.columns[column] = Some(built);
        } else {
            self.bytes -= built.counted_bytes();
        }
    }

    fn build_rows(
        &mut self,
        (data, formats): (&SheetData, Option<&FindFormats>),
        column: usize,
        rows: Range<usize>,
    ) {
        let base = data.cells.column_start(column);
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

    /// The cells at `indices` are one run. `literal` has the run's kind bytes and payloads from the
    /// given index on, when its cells are plain sources; cells past its slices are empty. With
    /// `formatted`, a number whose cell has a number format keeps the text it shows.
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

    /// `number` is there when the row is a literal number. A search compares only a finite number
    /// by its bytes.
    fn push_number(&mut self, number: Option<f64>) {
        match number.filter(|value| value.is_finite()) {
            Some(value) => self.push_text(NumberText::of(value).as_str().as_bytes()),
            None => self.push_row(None),
        }
    }

    /// A text longer than a row's length byte is not kept: a search writes it again.
    fn push_text(&mut self, text: &[u8]) {
        if u8::try_from(text.len()).is_ok() {
            self.push_row(Some(text));
        } else {
            self.push_number_without_text();
        }
    }

    fn push_number_without_text(&mut self) {
        self.building.lacks_a_number = true;
        self.push_row(None);
    }

    fn push_row(&mut self, text: Option<&[u8]>) {
        self.bytes += ROW_BYTES + text.map_or(0, <[u8]>::len);
        self.building.push(text);
    }
}

/// `literal` has a run's kind bytes and payloads from the given index on. Returns `None` for any
/// other cell.
fn literal_number(literal: Option<(RawCells<'_>, usize)>, index: usize) -> Option<f64> {
    literal.and_then(|(sources, first)| {
        let raw = *sources.kinds.get(index - first)?;
        (raw == KIND_NUMBER).then(|| payload_num(sources.payloads[index - first]))
    })
}

/// A number in a number format keeps the text it shows. This is the text family's code: formats are
/// set only while that family is resident.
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
                Some(FormattedText::Shown(text)) => texts.push_text(text.as_bytes()),
                Some(FormattedText::Filled) | None => texts.push_number_without_text(),
            },
            None => texts.push_number(number),
        }
    }
}

struct ShownIn<'a> {
    formats: &'a FindFormats,
    cells: &'a CellStorage,
    column: usize,
}

impl NumberTexts {
    /// The texts are current for `sheet`, the formats of generation `formats` and what the cells
    /// hold now.
    pub(super) fn are_current(&self, sheet: SheetHandle, formats: u64) -> bool {
        self.sheet == sheet
            && self.revision == values_revision()
            && self.formats == formats
            && !self.skipped
    }

    /// Returns `None` for a column that is not built or holds no number.
    pub(super) fn column(&self, column: usize) -> Option<&ColumnTexts> {
        self.columns.get(column)?.as_ref()
    }
}
