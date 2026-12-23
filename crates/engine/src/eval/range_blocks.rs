//! A range opened once and read in blocks, a column of some rows at a time.
//!
//! Typed cells are read where the sheet stores them. Rows with results of
//! formulas, or on pages with edits, are copied first, so a function sees only
//! kinds and payloads. This is the one place that knows whether a formula in a
//! range is calculated yet.

use std::ops::Range;

use crate::cells::RawCells;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    CellRange, FormulaError, StringStorage, FORMULA_RECURSION_LIMIT, KIND_NUMBER, LITERAL_KIND_BITS,
};

use super::cells::{ColumnRows, ColumnValues, ValueSlice};
use super::clipped_range::ClippedRange;
use super::preview_limits::RangeRead;
use super::{not_loaded, preview_limits, EvalAt, EvalPass};

/// Cells that are read a column of some rows at a time.
pub(super) trait Blocks {
    /// The rows and columns that hold cells; those past them are empty.
    fn stored_shape(&self) -> (usize, usize);

    /// `rows` of one column, both counted from the first cell. They are all
    /// stored or all past the stored ones. `#GETTING_DATA` for a cell that isn't
    /// loaded.
    fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut Option<BlockCopy>,
        pass: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError>;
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
}

/// Room for rows that can't be read in place. It takes none until then.
#[derive(Default)]
pub(super) struct BlockCopy {
    kinds: Vec<u8>,
    payloads: Vec<u64>,
    /// Values of formulas whose results aren't in the sheet yet.
    values: ColumnValues,
}

impl BlockCopy {
    fn stored<'s>(&'s self, texts: &'s StringStorage) -> ColumnRows<'s> {
        ColumnRows::Each(ValueSlice::stored(&self.kinds, &self.payloads, texts))
    }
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
        let (rows, columns) = if is_past_edge {
            (0, 0)
        } else {
            preview_limits::range(
                data,
                (row_start, col_start),
                (rows, columns),
                RangeRead::Typed,
            )?;
            (rows, columns)
        };

        Ok(Self {
            store,
            data,
            sheet: range.sheet,
            first_row: row_start,
            first_column: col_start,
            rows,
            columns,
            depth,
        })
    }

    /// Whether cells may be read without [`CellStore::eval_at`], which gives an
    /// error for each cell when formulas are nested too deep.
    #[inline]
    fn reads_storage(&self) -> bool {
        #[cfg(test)]
        if super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get) {
            return false;
        }
        self.depth < FORMULA_RECURSION_LIMIT
    }

    #[inline(never)]
    fn copied<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut BlockCopy,
        pass: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError> {
        let texts = &self.store.strings;
        if self.reads_storage()
            && (self.copy_page(column, rows.clone(), copy)
                || self.copy_results(column, rows.clone(), copy, pass)?)
        {
            return Ok(copy.stored(texts));
        }

        // A formula may read this range before its cells are calculated, for
        // example through OFFSET. Asking for each value calculates it.
        let at = EvalAt::new(self.sheet, self.depth + 1);
        copy.values = ColumnValues::with_capacity(rows.len());
        for row in rows.clone() {
            if !self.data.cells.is_loaded(row, column) {
                return Err(not_loaded::unread_cell());
            }
            let value = self.store.eval_at(at, row, column, pass);
            copy.values.push(value);
        }
        Ok(ColumnRows::Each(copy.values.slice(0, rows.len())))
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
    ) -> Result<bool, FormulaError> {
        if !pass.results.has_final_inputs() {
            return Ok(false);
        }

        copy.kinds.reserve(rows.len());
        copy.payloads.reserve(rows.len());
        for row in rows {
            if !self.data.cells.is_loaded(row, column) {
                return Err(not_loaded::unread_cell());
            }
            let settled = self.store.settled_cell(self.data, (row, column), pass);
            let Some((kind, payload)) = settled else {
                return Ok(false);
            };
            copy.kinds.push(kind);
            copy.payloads.push(payload);
        }
        Ok(true)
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
    ) -> Result<ColumnRows<'s>, FormulaError> {
        if rows.start >= self.rows || column >= self.columns {
            return Ok(ColumnRows::EMPTY);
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
                return Ok(ColumnRows::Each(
                    values.with_only_numbers(kinds_seen.are_numbers()),
                ));
            }
        }

        self.copied(at, sheet_rows, copy.insert(BlockCopy::default()), pass)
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
