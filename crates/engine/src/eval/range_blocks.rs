//! A range opened once and read in blocks, a column of some rows at a time.
//!
//! Typed cells are read where the sheet stores them. Rows with results of
//! formulas, or on pages with edits, are copied first, so a function sees only
//! kinds and payloads. This is the one place that knows whether a formula in a
//! range is calculated yet: rows with one that isn't are read cell by cell.

use std::cell::OnceCell;
use std::ops::Range;

use crate::cells::{CellStorage, RawCells};
use crate::store::CellStore;
use crate::types::{
    CellRange, FormulaError, StringStorage, Value, FORMULA_RECURSION_LIMIT, KIND_NUMBER,
    LITERAL_KIND_BITS,
};

use super::cells::{ColumnRows, ValueSlice};
use super::clipped_range::ClippedRange;
use super::preview_limits::RangeRead;
use super::settled_columns::SettledRange;
use super::{not_loaded, preview_limits, EvalAt, EvalPass};

/// Cells that are read a column of some rows at a time.
pub(super) trait Blocks {
    /// The rows and columns that hold cells; those past them are empty.
    fn stored_shape(&self) -> (usize, usize);

    /// `rows` of one column, both counted from the first cell. They are all
    /// stored or all past the stored ones. `None` when a cell isn't loaded or not
    /// calculated yet; only [`SingleCells::cell`] reads those.
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>>;
}

pub(super) trait SingleCells: Blocks {
    /// One cell, whose formula is calculated first if it has to be. The caller
    /// asks row by row, one range after the other: in a loop of formulas that
    /// only OFFSET or INDIRECT closes, the order decides which cell shows 0.
    /// `#GETTING_DATA` when the cell isn't loaded.
    fn cell(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError>;
}

/// The part of a range that its sheet stores, which may be nothing, where all
/// cells are typed. Most formulas need no more than this.
#[derive(Clone, Copy)]
pub(super) struct TypedCells<'a> {
    cells: &'a CellStorage,
    texts: &'a StringStorage,
    first_row: usize,
    first_column: usize,
    rows: usize,
    columns: usize,
}

/// Any range: with [`TypedCells`], results of formulas, pages and formulas that
/// aren't calculated yet.
pub(super) struct RangeBlocks<'a> {
    stored: TypedCells<'a>,
    store: &'a CellStore,
    depth: usize,
    written: CellRange,
    /// The results of a list that several formulas read, once a block needs them.
    settled: OnceCell<Option<SettledRange>>,
}

/// Room for rows that can't be read in place. It takes none until then.
#[derive(Default)]
pub(super) struct BlockCopy {
    kinds: Vec<u8>,
    payloads: Vec<u64>,
}

impl<'a> TypedCells<'a> {
    /// `#REF!` for a sheet that is gone.
    #[inline]
    pub(super) fn open(store: &'a CellStore, range: CellRange) -> Result<Self, FormulaError> {
        let typed = Self::open_charged(store, range)?;
        if typed.rows > 0 {
            let first = (typed.first_row, typed.first_column);
            let size = (typed.rows, typed.columns);
            let data = &store.sheets[range.sheet];
            preview_limits::range(data, first, size, RangeRead::Typed)?;
        }
        Ok(typed)
    }

    /// [`Self::open`] for a read that the preview's limits already count.
    #[inline]
    fn open_charged(store: &'a CellStore, range: CellRange) -> Result<Self, FormulaError> {
        let clipped = ClippedRange::of(store, range)?;
        let data = &store.sheets[range.sheet];
        let first = (clipped.row_start, clipped.col_start);
        let (rows, columns) = if clipped.is_past_edge {
            (0, 0)
        } else {
            (clipped.rows, clipped.columns)
        };

        Ok(Self {
            cells: &data.cells,
            texts: &store.strings,
            first_row: first.0,
            first_column: first.1,
            rows,
            columns,
        })
    }

    /// `None` when a cell isn't typed.
    #[inline]
    fn typed_column(&self, column: usize, rows: Range<usize>) -> Option<ColumnRows<'a>> {
        if rows.start >= self.rows || column >= self.columns {
            return Some(ColumnRows::EMPTY);
        }

        let dense = self.cells.dense_column(self.first_column + column)?;
        let RawCells { kinds, payloads } = dense.raw_slices();
        let sheet_rows = self.first_row + rows.start..self.first_row + rows.end;
        let kinds_here = &kinds[sheet_rows.clone()];
        let kinds_seen = KindsSeen::of(kinds_here);
        kinds_seen.are_typed().then(|| {
            let values = ValueSlice::stored(kinds_here, &payloads[sheet_rows], self.texts);
            ColumnRows::Each(values.with_only_numbers(kinds_seen.are_numbers()))
        })
    }
}

impl Blocks for TypedCells<'_> {
    #[inline]
    fn stored_shape(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    #[inline]
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        _: &'s mut Option<BlockCopy>,
        _: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>> {
        self.typed_column(column, rows)
    }
}

/// Whether cells may be read without [`CellStore::eval_at`], which gives an error
/// for each cell when formulas are nested too deep.
#[cfg(not(test))]
pub(super) const fn reads_storage(depth: usize) -> bool {
    depth < FORMULA_RECURSION_LIMIT
}

/// Tests turn it off, to compare it with reading cell by cell.
#[cfg(test)]
pub(super) fn reads_storage(depth: usize) -> bool {
    let is_off = super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get);
    depth < FORMULA_RECURSION_LIMIT && !is_off
}

impl<'a> RangeBlocks<'a> {
    pub(super) fn open(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let stored = TypedCells::open(store, range)?;
        Ok(Self::around(stored, store, range, depth))
    }

    /// [`Self::open`] for a read that the preview's limits already count.
    pub(super) fn open_charged(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let stored = TypedCells::open_charged(store, range)?;
        Ok(Self::around(stored, store, range, depth))
    }

    /// The range whose stored part is `stored`.
    pub(super) const fn around(
        stored: TypedCells<'a>,
        store: &'a CellStore,
        written: CellRange,
        depth: usize,
    ) -> Self {
        Self {
            stored,
            store,
            depth,
            written,
            settled: OnceCell::new(),
        }
    }

    #[inline(never)]
    fn copied<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut BlockCopy,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>> {
        if !reads_storage(self.depth) {
            return None;
        }

        let texts = self.stored.texts;
        if !self.copy_page(column, rows.clone(), copy) {
            if let Some(settled) = self.settled_list(pass) {
                let RawCells { kinds, payloads } = settled.raw();
                let first_row = self.stored.first_row;
                let here = rows.start - first_row..rows.end - first_row;
                let values = ValueSlice::stored(&kinds[here.clone()], &payloads[here], texts);
                return Some(ColumnRows::Each(values));
            }
            if !self.copy_results(column, rows, copy, pass) {
                return None;
            }
        }
        Some(ColumnRows::Each(ValueSlice::stored(
            &copy.kinds,
            &copy.payloads,
            texts,
        )))
    }

    /// The results of this list, if it is one column that is read more than once.
    fn settled_list(&self, pass: &mut EvalPass<'_>) -> Option<&SettledRange> {
        if self.stored.columns != 1 {
            return None;
        }

        let read = || {
            let (_, is_repeated) = self.store.known_list(self.written, pass);
            is_repeated
                .then(|| self.store.settled_range(self.written, self.depth, pass))
                .flatten()
        };
        self.settled.get_or_init(read).as_ref()
    }

    /// Copies rows of one page that hold typed cells only, `false` when they
    /// hold anything else.
    fn copy_page(&self, column: usize, rows: Range<usize>, copy: &mut BlockCopy) -> bool {
        let cells = self.stored.cells;
        if !cells.is_paged() {
            return false;
        }

        let mut touched = rows.start;
        while touched < rows.end {
            cells.touch_tile(touched, column, column);
            touched = cells.next_page_row(touched);
        }

        let first = cells.index(rows.start, column);
        let run = cells.tile_run(first, first + rows.len());
        if run.end - run.start != rows.len() {
            return false;
        }
        let Some(RawCells { kinds, payloads }) = run.clean_sources() else {
            return false;
        };
        if kinds.len() != rows.len() || !KindsSeen::of(kinds).are_typed() {
            return false;
        }

        copy.kinds.extend_from_slice(kinds);
        copy.payloads.extend_from_slice(payloads);
        true
    }

    /// Copies rows whose formulas all have their results in the sheet, `false`
    /// when one doesn't.
    fn copy_results(
        &self,
        column: usize,
        rows: Range<usize>,
        copy: &mut BlockCopy,
        pass: &EvalPass<'_>,
    ) -> bool {
        if !pass.results.has_final_inputs() {
            return false;
        }

        let data = &self.store.sheets[self.written.sheet];
        copy.kinds.reserve(rows.len());
        copy.payloads.reserve(rows.len());
        for row in rows {
            if !data.cells.is_loaded(row, column) {
                return false;
            }
            let settled = self.store.settled_cell(data, (row, column), pass);
            let Some((kind, payload)) = settled else {
                return false;
            };
            copy.kinds.push(kind);
            copy.payloads.push(payload);
        }
        true
    }
}

impl Blocks for RangeBlocks<'_> {
    fn stored_shape(&self) -> (usize, usize) {
        self.stored.stored_shape()
    }

    #[inline]
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>> {
        if reads_storage(self.depth) {
            let typed = self.stored.typed_column(column, rows.clone());
            if typed.is_some() {
                return typed;
            }
        }

        let TypedCells {
            first_row,
            first_column,
            ..
        } = self.stored;
        let sheet_rows = first_row + rows.start..first_row + rows.end;
        let room = copy.insert(BlockCopy::default());
        self.copied(first_column + column, sheet_rows, room, pass)
    }
}

impl SingleCells for RangeBlocks<'_> {
    fn cell(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let stored = &self.stored;
        if row >= stored.rows || column >= stored.columns {
            return Ok(Value::Blank);
        }

        let (sheet_row, sheet_column) = (stored.first_row + row, stored.first_column + column);
        if !stored.cells.is_loaded(sheet_row, sheet_column) {
            return Err(not_loaded::unread_cell());
        }

        let at = EvalAt::new(self.written.sheet, self.depth + 1);
        Ok(self.store.eval_at(at, sheet_row, sheet_column, pass))
    }
}

/// The bits in which any of some kinds differs from that of a number.
#[derive(Clone, Copy)]
struct KindsSeen(u8);

impl KindsSeen {
    /// Takes eight kinds at once, so a long column hardly feels it.
    #[inline]
    fn of(kinds: &[u8]) -> Self {
        const NUMBERS: u64 = u64::from_ne_bytes([KIND_NUMBER; 8]);
        let (words, rest) = kinds.as_chunks::<8>();
        let differing = words
            .iter()
            .fold(0, |any, &word| any | (u64::from_ne_bytes(word) ^ NUMBERS));
        let in_words = differing
            .to_ne_bytes()
            .iter()
            .fold(0, |any, &bits| any | bits);
        Self(
            rest.iter()
                .fold(in_words, |any, &kind| any | (kind ^ KIND_NUMBER)),
        )
    }

    /// Whether no cell holds a formula or a spilled value.
    const fn are_typed(self) -> bool {
        self.0 & !LITERAL_KIND_BITS == 0
    }

    const fn are_numbers(self) -> bool {
        self.0 == 0
    }
}

const _: () = assert!(
    KIND_NUMBER & !LITERAL_KIND_BITS == 0,
    "a number has no bit that tells a formula"
);
