//! A range opened once and read in blocks, a column of some rows at a time.
//!
//! Typed cells are read where the sheet stores them. Rows with results of
//! formulas, or on pages with edits, are copied first, so a function sees only
//! kinds and payloads. This is the one place that knows whether a formula in a
//! range is calculated yet.

use std::ops::Range;

use crate::cells::RawCells;
use crate::store::CellStore;
use crate::types::{
    CellRange, FormulaError, StringStorage, FORMULA_RECURSION_LIMIT, LITERAL_KIND_BITS,
};

use super::cells::{ColumnRows, ColumnValues, ValueSlice};
use super::not_loaded;
use super::preview_limits::RangeRead;
use super::range_view::RangeView;
use super::{EvalAt, EvalPass};

pub(super) struct RangeBlocks<'a> {
    view: RangeView<'a>,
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
    pub(super) fn open(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let view = RangeView::clipped(store, range, depth)?;
        view.charge_preview(RangeRead::Typed)?;
        Ok(Self { view })
    }

    /// The rows and columns that the sheet stores of the range. Cells past them
    /// are empty.
    pub(super) const fn stored_shape(&self) -> (usize, usize) {
        if self.view.is_past_edge {
            (0, 0)
        } else {
            self.view.shape()
        }
    }

    /// `rows` of one column, both counted from the start of the range. They are
    /// all stored or all past the stored ones. `#GETTING_DATA` for a cell that
    /// isn't loaded.
    #[inline]
    pub(super) fn column<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut BlockCopy,
        pass: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError> {
        let (stored_rows, stored_columns) = self.stored_shape();
        if rows.start >= stored_rows || column >= stored_columns {
            return Ok(ColumnRows::EMPTY);
        }

        let RangeView {
            row_start,
            col_start,
            data,
            store,
            ..
        } = self.view;
        let at = col_start + column;
        let sheet_rows = row_start + rows.start..row_start + rows.end;

        if let Some(dense) = data.cells.dense_column(at) {
            let RawCells { kinds, payloads } = dense.raw_slices();
            let kinds_here = &kinds[sheet_rows.clone()];
            if self.reads_storage() && are_typed(kinds_here) {
                let values = ValueSlice::stored(kinds_here, &payloads[sheet_rows], &store.strings);
                return Ok(ColumnRows::Each(values));
            }
        }

        self.copied(at, sheet_rows, copy, pass)
    }

    /// Whether cells may be read without [`CellStore::eval_at`], which gives an
    /// error for each cell when formulas are nested too deep.
    #[inline]
    fn reads_storage(&self) -> bool {
        #[cfg(test)]
        if super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get) {
            return false;
        }
        self.view.depth < FORMULA_RECURSION_LIMIT
    }

    #[inline(never)]
    fn copied<'s>(
        &'s self,
        column: usize,
        rows: Range<usize>,
        copy: &'s mut BlockCopy,
        pass: &mut EvalPass<'_>,
    ) -> Result<ColumnRows<'s>, FormulaError> {
        let texts = &self.view.store.strings;
        if self.reads_storage()
            && (self.copy_page(column, rows.clone(), copy)
                || self.copy_results(column, rows.clone(), copy, pass)?)
        {
            return Ok(copy.stored(texts));
        }

        // A formula may read this range before its cells are calculated, for
        // example through OFFSET. Asking for each value calculates it.
        let RangeView {
            store,
            data,
            sheet,
            depth,
            ..
        } = self.view;
        copy.values = ColumnValues::with_capacity(rows.len());
        for row in rows.clone() {
            if !data.cells.is_loaded(row, column) {
                return Err(not_loaded::unread_cell());
            }
            let value = store.eval_at(EvalAt::new(sheet, depth + 1), row, column, pass);
            copy.values.push(value);
        }
        Ok(ColumnRows::Each(copy.values.slice(0, rows.len())))
    }

    /// Copies rows of one page that hold typed cells only, `false` when they
    /// hold anything else.
    fn copy_page(&self, column: usize, rows: Range<usize>, copy: &mut BlockCopy) -> bool {
        let cells = &self.view.data.cells;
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
        if kinds.len() != rows.len() || !are_typed(kinds) {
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

        let RangeView { store, data, .. } = self.view;
        copy.kinds.reserve(rows.len());
        copy.payloads.reserve(rows.len());
        for row in rows {
            if !data.cells.is_loaded(row, column) {
                return Err(not_loaded::unread_cell());
            }
            let Some((kind, payload)) = store.settled_cell(data, (row, column), pass) else {
                return Ok(false);
            };
            copy.kinds.push(kind);
            copy.payloads.push(payload);
        }
        Ok(true)
    }
}

/// Whether no cell holds a formula or a spilled value. It takes eight kinds at
/// once, so a long column doesn't feel it.
#[inline]
fn are_typed(kinds: &[u8]) -> bool {
    let (words, rest) = kinds.as_chunks::<8>();
    let any_word = words
        .iter()
        .fold(0, |any, &word| any | u64::from_ne_bytes(word));
    let any_kind = any_word
        .to_ne_bytes()
        .iter()
        .chain(rest)
        .fold(0, |any, &kind| any | kind);
    any_kind & !LITERAL_KIND_BITS == 0
}
