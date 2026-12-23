//! A range opened once and read in blocks, a column of some rows at a time.
//!
//! Typed cells are read where the sheet stores them. Rows with results of
//! formulas, or on pages with edits, are copied first, so a function sees only
//! kinds and payloads. This is the one place that knows whether a formula in a
//! range is calculated yet: rows with one that isn't are read cell by cell.

use std::cell::OnceCell;
use std::ops::Range;

use crate::cells::RawCells;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    CellRange, FormulaError, Value, FORMULA_RECURSION_LIMIT, KIND_NUMBER, LITERAL_KIND_BITS,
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
    /// calculated yet; only [`Self::cell`] reads those.
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>>;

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

pub(super) struct RangeBlocks<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    sheet: SheetHandle,
    first_row: usize,
    first_column: usize,
    /// What the sheet stores of the range, which may be nothing.
    rows: usize,
    columns: usize,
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

impl<'a> RangeBlocks<'a> {
    /// `#REF!` for a sheet that is gone.
    #[inline]
    pub(super) fn open(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let ClippedRange {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
        } = ClippedRange::of(store, range)?;
        let data = &store.sheets[range.sheet];
        let (stored_rows, stored_columns) = if is_past_edge {
            (0, 0)
        } else {
            (rows, columns)
        };
        if !is_past_edge {
            preview_limits::range(
                data,
                (row_start, col_start),
                (rows, columns),
                RangeRead::Typed,
            )?;
        }

        Ok(Self {
            store,
            data,
            sheet: range.sheet,
            first_row: row_start,
            first_column: col_start,
            rows: stored_rows,
            columns: stored_columns,
            depth,
            written: range,
            settled: OnceCell::new(),
        })
    }

    /// Whether cells may be read without [`CellStore::eval_at`], which gives an
    /// error for each cell when formulas are nested too deep.
    #[inline]
    #[cfg(not(test))]
    const fn reads_storage(&self) -> bool {
        self.depth < FORMULA_RECURSION_LIMIT
    }

    /// Tests turn it off, to compare it with reading cell by cell.
    #[cfg(test)]
    fn reads_storage(&self) -> bool {
        let is_off = super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get);
        self.depth < FORMULA_RECURSION_LIMIT && !is_off
    }

    #[inline(never)]
    fn copied<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut BlockCopy,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>> {
        if !self.reads_storage() {
            return None;
        }

        let texts = &self.store.strings;
        if !self.copy_page(column, rows.clone(), copy) {
            if let Some(settled) = self.settled_list(pass) {
                let RawCells { kinds, payloads } = settled.raw();
                let here = rows.start - self.first_row..rows.end - self.first_row;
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
        if self.columns != 1 {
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
        let cells = &self.data.cells;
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

        copy.kinds.reserve(rows.len());
        copy.payloads.reserve(rows.len());
        for row in rows {
            if !self.data.cells.is_loaded(row, column) {
                return false;
            }
            let settled = self.store.settled_cell(self.data, (row, column), pass);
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
    #[inline]
    fn stored_shape(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    #[inline]
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Option<ColumnRows<'s>> {
        if rows.start >= self.rows || column >= self.columns {
            return Some(ColumnRows::EMPTY);
        }

        let at = self.first_column + column;
        let sheet_rows = self.first_row + rows.start..self.first_row + rows.end;
        if let Some(dense) = self.data.cells.dense_column(at) {
            let RawCells { kinds, payloads } = dense.raw_slices();
            let kinds_here = &kinds[sheet_rows.clone()];
            let kinds_seen = KindsSeen::of(kinds_here);
            if self.reads_storage() && kinds_seen.are_typed() {
                let values =
                    ValueSlice::stored(kinds_here, &payloads[sheet_rows], &self.store.strings);
                return Some(ColumnRows::Each(
                    values.with_only_numbers(kinds_seen.are_numbers()),
                ));
            }
        }

        self.copied(at, sheet_rows, copy.insert(BlockCopy::default()), pass)
    }

    fn cell(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        if row >= self.rows || column >= self.columns {
            return Ok(Value::Blank);
        }

        let (sheet_row, sheet_column) = (self.first_row + row, self.first_column + column);
        if !self.data.cells.is_loaded(sheet_row, sheet_column) {
            return Err(not_loaded::unread_cell());
        }

        let at = EvalAt::new(self.sheet, self.depth + 1);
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
