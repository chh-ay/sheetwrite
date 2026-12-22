//! The results of a range with formulas, read once for all formulas that read
//! the range. In the form of stored literals, they take the same indexes and
//! column scans.

use std::rc::Rc;

use super::range_view::{LiteralColumn, RangeView, COLUMN_KIND_BITS};
use super::{cell_key, formula_error_with_entry, EvalPass};

use crate::cells::{encode_num, RawCells};
use crate::convert::u32_from_usize;
use crate::sheet::SheetData;
use crate::store::CellStore;
use crate::types::{
    CellRange, FormulaError, FORMULA_RECURSION_LIMIT, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER,
};

#[cfg(test)]
thread_local! {
    /// The cells read into settled columns, so tests can tell that a range is
    /// read once and not once per formula.
    pub(super) static CELLS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The value kinds and payloads of a range clipped to its sheet, one column
/// after the other.
pub(super) struct SettledColumns {
    pub(super) rows: usize,
    pub(super) columns: usize,
    kinds: Vec<u8>,
    payloads: Vec<u64>,
    /// Whether a cell shows an error.
    has_error: bool,
}

impl SettledColumns {
    pub(super) fn raw(&self) -> RawCells<'_> {
        RawCells {
            kinds: &self.kinds,
            payloads: &self.payloads,
        }
    }

    /// The column of a range of one column, as [`RangeView::literal_columns`]
    /// gives a stored one: `None` with an error in it.
    pub(super) fn only_column(&self) -> Option<LiteralColumn<'_>> {
        (self.columns == 1 && !self.has_error).then_some(LiteralColumn {
            kinds: &self.kinds,
            payloads: &self.payloads,
        })
    }

    pub(super) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u8>(self.kinds.len(), self.kinds.capacity());
        stats.add_vec::<u64>(self.payloads.len(), self.payloads.capacity());
    }
}

impl CellStore {
    /// The values of `range` when several formulas read it and none of them can
    /// change any more in this pass. `None` sends the caller to its own read,
    /// which also gives the errors of a range that is too large or not loaded.
    pub(super) fn settled_columns(
        &self,
        range: CellRange,
        depth: usize,
        pass: &mut EvalPass<'_>,
    ) -> Option<Rc<SettledColumns>> {
        #[cfg(test)]
        if super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get) {
            return None;
        }

        if !pass.results.has_final_inputs() || depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }
        let (group, groups) = self.graph.index()?.shared_range_group(range)?;
        if let Some(known) = pass.results.lookup_states().settled(group, groups) {
            return Some(Rc::clone(known));
        }

        let columns = Rc::new(self.read_settled(range, depth, pass)?);
        pass.results
            .lookup_states()
            .keep_settled(group, groups, Rc::clone(&columns));
        Some(columns)
    }

    #[inline(never)]
    fn read_settled(
        &self,
        range: CellRange,
        depth: usize,
        pass: &EvalPass<'_>,
    ) -> Option<SettledColumns> {
        let view = RangeView::new(self, range, depth).ok()?;
        let (rows, columns) = view.shape();
        let total = rows * columns;
        let cells = &view.data.cells;
        let last_row = view.row_start + rows - 1;
        let last_column = view.col_start + columns - 1;
        if cells.is_paged()
            && !cells.range_fully_loaded(view.row_start, view.col_start, last_row, last_column)
        {
            return None;
        }

        let mut settled = SettledColumns {
            rows,
            columns,
            kinds: Vec::with_capacity(total),
            payloads: Vec::with_capacity(total),
            has_error: false,
        };
        for column in view.col_start..=last_column {
            for row in view.row_start..=last_row {
                let (kind, payload) = self.settled_cell(view.data, (row, column), pass)?;
                settled.has_error |= kind & !COLUMN_KIND_BITS != 0;
                settled.kinds.push(kind);
                settled.payloads.push(payload);
            }
        }
        #[cfg(test)]
        CELLS_READ.with(|count| count.set(count.get() + total));

        view.check_text_budget(total).ok()?;
        Some(settled)
    }

    /// The kind and payload of the value that [`CellStore::eval_at`] gives for a
    /// loaded cell. `None` while the cell waits for its result, and for an error
    /// that a later pass resolves.
    fn settled_cell(
        &self,
        data: &SheetData,
        (row, column): (usize, usize),
        pass: &EvalPass<'_>,
    ) -> Option<(u8, u64)> {
        let index = data.cells.index(row, column);
        let (source_kind, source_payload) = data.cells.source_at(index);
        if source_kind == KIND_EMPTY {
            return Some(
                data.cells
                    .calculated_cell_at(index)
                    .unwrap_or((KIND_EMPTY, 0)),
            );
        }
        if source_kind != KIND_FORMULA {
            return Some((source_kind, source_payload));
        }

        let key = cell_key(row, column)?;
        let id = data.formulas.id(key)?;
        let is_affected = pass.affected.contains(id);
        if is_affected && !pass.results.is_settled(id) {
            return None;
        }
        let source_error = if is_affected {
            None
        } else {
            formula_error_with_entry(data, key, self.formula_slots.get(id))
        };
        let (kind, payload) = match source_error {
            Some(error) => (KIND_ERROR, u64::from(u32_from_usize(error.slot()))),
            None => data
                .cells
                .calculated_cell_at(index)
                .unwrap_or_else(|| (KIND_NUMBER, encode_num(data.cells.num_at(index)))),
        };

        let waits = kind == KIND_ERROR
            && matches!(
                FormulaError::from_calculated_or_value_error(payload),
                FormulaError::Loading | FormulaError::Circular
            );
        (!waits).then_some((kind, payload))
    }
}
