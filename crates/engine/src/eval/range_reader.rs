//! Streaming, row-major reads of one cell range.
//!
//! [`RangeReader`] hands the values out one at a time, so a reduction or
//! criteria fold runs without materializing the range into a list. The
//! error-stopping `next` path reports the same failures as the list-building
//! path (`CellStore::eval_range_values`): an unloaded cell and an error cell
//! both stop the walk at the same cell. `next_allow_errors` instead returns
//! error cells as values for criteria ranges.

use super::clipped_range::written_cells;
use super::preview_limits::RangeRead;
use super::range_view::{LiteralColumns, RangeView};
use super::{not_loaded, EvalAt, EvalPass, LiteralSources};

use crate::convert::f64_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value, KIND_EMPTY};

#[cfg(test)]
thread_local! {
    /// Tests turn literal and settled columns off to compare the searches and
    /// kernels that use them with the cell-by-cell walk.
    pub(crate) static LITERAL_COLUMNS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A cell's result as the literal-column tests compare it: the number by its
/// bits, so two NaNs or two signed zeros compare as the kernels wrote them.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CellResult {
    pub(crate) kind: u8,
    pub(crate) number_bits: u64,
    pub(crate) text: Option<String>,
}

#[cfg(test)]
impl From<crate::store::CellOut> for CellResult {
    fn from(cell: crate::store::CellOut) -> Self {
        Self {
            kind: cell.kind(),
            number_bits: cell.num().to_bits(),
            text: cell.string(),
        }
    }
}

/// A one-pass cursor over a rectangle of cells in row-major order.
pub(crate) struct RangeReader<'a> {
    view: RangeView<'a>,
    /// Present when dense literal sources may bypass `eval_at`.
    literals: Option<LiteralSources<'a>>,
    row: usize,
    column: usize,
    row_start: usize,
    row_end: usize,
    col_start: usize,
    col_end: usize,
    /// First row after the current band of source pages.
    tile_end_row: usize,
}

impl<'a> RangeReader<'a> {
    /// Prepares a walk over `range`. The structural checks match
    /// `eval_range_values`: a missing sheet is `#REF!`. The walk keeps no
    /// values, so unlike the list it has no cell limit, as Excel has none.
    pub(crate) fn new(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        Self::with_read(store, range, depth, RangeRead::Typed)
    }

    /// Prepares a numeric scan whose non-number cells use per-cell evaluation.
    pub(crate) fn numbers(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        Self::with_read(store, range, depth, RangeRead::Numbers)
    }

    fn with_read(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
        read: RangeRead,
    ) -> Result<Self, FormulaError> {
        let view = RangeView::clipped(store, range, depth)?;
        let (rows, columns) = view.shape();
        view.charge_preview(read)?;

        let literals = LiteralSources::new(view.data, depth);
        let row_start = view.row_start;
        let col_start = view.col_start;
        Ok(Self {
            view,
            literals,
            row: row_start,
            column: col_start,
            row_start,
            row_end: row_start + rows - 1,
            col_start,
            col_end: col_start + columns - 1,
            tile_end_row: 0,
        })
    }

    /// The number of rows and columns the walk covers, after clamping to the
    /// sheet's used extent.
    pub(crate) const fn shape(&self) -> (usize, usize) {
        (
            self.row_end - self.row_start + 1,
            self.col_end - self.col_start + 1,
        )
    }

    /// The rows and columns the sheet stores of the range.
    pub(super) const fn stored_shape(&self) -> (usize, usize) {
        if self.view.is_past_edge {
            (0, 0)
        } else {
            self.view.shape()
        }
    }

    /// The range as the formula writes it.
    pub(super) const fn written(&self) -> CellRange {
        self.view.written
    }

    /// Whether every cell of the range that isn't stored is known to be empty.
    pub(super) fn has_empty_end(&self) -> bool {
        let (rows, columns) = self.stored_shape();
        written_cells(self.written()) == f64_from_usize(rows) * f64_from_usize(columns)
            || self.view.store.unstored_cells_are_empty(self.view.sheet)
    }

    /// Goes on with `rows`, counted from the start of the range, and `columns`.
    /// The cells past the stored ones are empty.
    pub(super) const fn cover(&mut self, rows: std::ops::Range<usize>, columns: usize) {
        self.row = self.row_start + rows.start;
        self.row_end = self.row_start + rows.end - 1;
        self.column = self.col_start;
        self.col_end = self.col_start + columns - 1;
    }

    /// Whether the sheet stores none of the range's cells, so all are empty.
    pub(crate) const fn is_past_edge(&self) -> bool {
        self.view.is_past_edge
    }

    /// The range's cells as dense column slices of raw kinds and payloads,
    /// when every cell is a literal number, text or boolean, or a blank that
    /// no spill writes into. `None` sends the caller to the cell-by-cell walk:
    /// paged storage, formula or spill cells, and reads at the depth limit,
    /// where literals go through `eval_at` and fail. Call it before reading.
    pub(crate) fn literal_columns(&self) -> Option<LiteralColumns<'a>> {
        self.view.literal_columns()
    }

    /// The range's results, when [`CellStore::settled_range`] keeps them.
    pub(super) fn settled_range(
        &self,
        pass: &mut EvalPass<'_>,
    ) -> Option<super::settled_columns::SettledRange> {
        let (_, is_repeated) = self.view.store.known_list(self.view.written, pass);
        if !is_repeated {
            return None;
        }

        self.view
            .store
            .settled_range(self.view.written, self.view.depth, pass)
    }

    /// The next value in row-major order, or `None` once the range is spent.
    /// An error cell stops the walk with that error.
    pub(crate) fn next(&mut self, pass: &mut EvalPass<'_>) -> Result<Option<Value>, FormulaError> {
        let Some(value) = self.next_allow_errors(pass)? else {
            return Ok(None);
        };

        if let Value::Error(error) = value {
            return Err(error);
        }

        Ok(Some(value))
    }

    /// Like [`Self::next`], but an error cell is handed back as a value.
    /// Criteria ranges read errors as plain values; only the summed range
    /// stops the walk.
    pub(crate) fn next_allow_errors(
        &mut self,
        pass: &mut EvalPass<'_>,
    ) -> Result<Option<Value>, FormulaError> {
        if self.row > self.row_end {
            return Ok(None);
        }

        let (rows, columns) = self.stored_shape();
        if self.row >= self.row_start + rows || self.column >= self.col_start + columns {
            self.advance();
            return Ok(Some(Value::Blank));
        }

        let index = self.view.data.cells.index(self.row, self.column);
        let value = if self.view.data.cells.is_paged() {
            self.paged_value_at(index, pass)?
        } else {
            if let Some(value) = self
                .literals
                .and_then(|sources| sources.value_at(&self.view.store.strings, index))
            {
                value
            } else {
                let RangeView {
                    store,
                    sheet,
                    depth,
                    ..
                } = self.view;
                store.dense_value_at(sheet, depth, (self.row, self.column), pass)
            }
        };

        self.advance();
        Ok(Some(value))
    }

    #[inline]
    const fn advance(&mut self) {
        self.column += 1;

        if self.column > self.col_end {
            self.column = self.col_start;
            self.row += 1;
        }
    }

    /// The value of a paged cell, or `Loading` when it is not resident. Out
    /// of line so dense walks keep a small loop body.
    #[inline(never)]
    fn paged_value_at(
        &mut self,
        index: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        if self.row >= self.tile_end_row {
            let (_, columns) = self.stored_shape();
            let col_end = self.col_end.min(self.col_start + columns - 1);
            self.view
                .data
                .cells
                .touch_tile(self.row, self.col_start, col_end);
            self.tile_end_row = self.view.data.cells.next_page_row(self.row);
        }

        let run = self.view.data.cells.tile_run(index, index + 1);
        if !run.is_loaded(index) {
            return Err(not_loaded::unread_cell());
        }

        if run.source(index).0 == KIND_EMPTY && run.resolved(index).0 == KIND_EMPTY {
            return Ok(Value::Blank);
        }

        Ok(self.view.store.eval_at(
            EvalAt::new(self.view.sheet, self.view.depth + 1),
            self.row,
            self.column,
            pass,
        ))
    }
}

impl CellStore {
    /// The value of a dense cell that is not a literal source: a formula is
    /// evaluated, and spill output, which shares the dense source slot, is
    /// read directly even when the source is empty.
    pub(super) fn dense_value_at(
        &self,
        sheet: SheetHandle,
        depth: usize,
        (row, column): (usize, usize),
        pass: &mut EvalPass<'_>,
    ) -> Value {
        let cells = &self.sheets[sheet].cells;
        let index = cells.index(row, column);
        if cells.source_kind_at(index) != KIND_EMPTY {
            return self.eval_at(EvalAt::new(sheet, depth + 1), row, column, pass);
        }

        let (kind, payload) = cells.calculated_cell_at(index).unwrap_or((KIND_EMPTY, 0));
        super::literal_cell_value(&self.strings, kind, payload)
    }
}

#[cfg(test)]
mod tests {
    use crate::formula_slots::{FormulaResults, FormulaWork};

    use super::RangeReader;
    use crate::eval::functions::FuncAccumulator;
    use crate::eval::EvalPass;
    use crate::sheet_handle::SheetHandle;
    use crate::store::CellStore;
    use crate::types::{CellRange, FormulaError, Value};

    /// The list-building path's row-major values, used as the reference.
    fn listed_values(store: &CellStore, range: CellRange) -> Result<Vec<Value>, FormulaError> {
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();

        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };
        let mut values = FuncAccumulator::default();
        store.eval_range_values(range, &mut pass, 0, &mut values)?;
        Ok(values
            .entries()
            .iter()
            .map(|entry| entry.value.clone())
            .collect())
    }

    /// The streaming path's row-major values, stopping at the first error.
    fn streamed_values(store: &CellStore, range: CellRange) -> Result<Vec<Value>, FormulaError> {
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();

        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };
        let mut reader = RangeReader::new(store, range, 0)?;
        let mut values = Vec::new();
        while let Some(value) = reader.next(&mut pass)? {
            values.push(value);
        }
        Ok(values)
    }

    #[test]
    fn wide_paged_streams_preserve_loading() {
        const COLUMNS: usize = 65;
        const ROWS: usize = 2;
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(COLUMNS + 1, ROWS, ROWS, 0, ROWS * COLUMNS);
        for column in 0..COLUMNS {
            crate::tests::support::write_number_column(&mut store, sheet, column, 0, &[0.0; ROWS]);
        }
        store.set_number(sheet, 0, 0, 7.0, 0);
        store.set_formula(sheet, 1, COLUMNS - 1, "=9", 0);
        store.recompute(sheet);

        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();

        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };
        let range = CellRange::new(SheetHandle::from_raw(sheet), 0, 0, 1, (COLUMNS - 1) as u32);
        let mut reader = RangeReader::new(&store, range, 0).unwrap();
        let mut count = 0;
        let mut sum = 0.0;
        while let Some(value) = reader.next(&mut pass).unwrap() {
            count += 1;
            if let Value::Number(number) = value {
                sum += number;
            }
        }
        assert_eq!(count, ROWS * COLUMNS);
        assert_eq!(sum, 16.0);

        // Extending the same multirow walk into one unknown column must still
        // stop at its first unloaded cell, not report a cached blank.
        let range = CellRange::new(SheetHandle::from_raw(sheet), 0, 0, 1, COLUMNS as u32);
        let mut reader = RangeReader::new(&store, range, 0).unwrap();
        for _ in 0..COLUMNS {
            assert!(reader.next(&mut pass).unwrap().is_some());
        }
        assert!(matches!(reader.next(&mut pass), Err(FormulaError::Loading)));
    }

    fn streamed_values_allowing_errors(
        store: &CellStore,
        range: CellRange,
    ) -> Result<Vec<Value>, FormulaError> {
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();

        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };
        let mut reader = RangeReader::new(store, range, 0)?;
        let mut values = Vec::new();
        while let Some(value) = reader.next_allow_errors(&mut pass)? {
            values.push(value);
        }
        Ok(values)
    }

    fn mixed_store() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 12);
        store.set_number(sheet, 0, 0, 1.5, 0);
        store.set_string(sheet, 0, 1, "café", 0);
        store.set_number(sheet, 1, 1, 2.5, 0);
        store.set_bool(sheet, 2, 0, true, 0);
        store.set_formula(sheet, 2, 1, "=A1+A2", 0);
        store.set_formula(sheet, 3, 0, "=1/0", 0);
        store.set_formula(sheet, 3, 1, "=\"x\"&\"y\"", 0);
        store.recompute(sheet);
        (store, sheet)
    }

    fn range(sheet: u32, r0: u32, c0: u32, r1: u32, c1: u32) -> CellRange {
        CellRange::new(SheetHandle::from_raw(sheet), r0, c0, r1, c1)
    }

    #[test]
    fn streaming_stops_where_the_list_path_stops() {
        let (store, sheet) = mixed_store();
        for candidate in [
            range(sheet, 0, 0, 3, 0),
            range(sheet, 3, 0, 3, 0),
            range(sheet, 1, 0, 3, 1),
            range(sheet, 12, 0, 13, 0),
            range(sheet, 1, 3, 2, 3),
        ] {
            assert_eq!(
                streamed_values(&store, candidate),
                listed_values(&store, candidate),
                "range {candidate:?}"
            );
        }
    }

    #[test]
    fn errors_continue_the_walk_only_when_asked() {
        let (store, sheet) = mixed_store();
        let candidate = range(sheet, 0, 0, 3, 1);
        assert_eq!(
            streamed_values(&store, candidate),
            Err(FormulaError::DivZero)
        );
        let values = streamed_values_allowing_errors(&store, candidate).unwrap();
        assert_eq!(values.len(), 8);
        assert_eq!(values[0], Value::Number(1.5));
        assert_eq!(values[1], Value::text("café"));
        assert_eq!(values[2], Value::Blank);
        assert_eq!(values[3], Value::Number(2.5));
        assert_eq!(values[4], Value::Bool(true));
        assert_eq!(values[5], Value::Number(1.5));
        assert_eq!(values[6], Value::Error(FormulaError::DivZero));
        assert_eq!(values[7], Value::text("xy"));
    }

    #[test]
    fn streaming_stops_on_a_cell_that_is_not_loaded() {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(2, 8, 4, 0, 0);
        store.begin_page_load();
        crate::tests::support::write_number_column(&mut store, sheet, 0, 0, &[1.0, 2.0, 3.0, 4.0]);
        store.commit_sources();
        let loaded = range(sheet, 0, 0, 3, 0);
        assert_eq!(
            streamed_values(&store, loaded),
            listed_values(&store, loaded)
        );
        assert_eq!(
            streamed_values(&store, range(sheet, 0, 0, 7, 0)),
            Err(FormulaError::Loading)
        );
        assert_eq!(
            streamed_values_allowing_errors(&store, range(sheet, 4, 0, 7, 0)),
            Err(FormulaError::Loading)
        );
    }
}
