//! The results of a range with formulas, read once for all formulas that read
//! the range. In the form of stored literals, they take the same indexes and
//! column scans.

use std::rc::Rc;

use super::lookup::ListPart;
use super::matrix::SPILL_MAX_BYTES;
use super::range_view::{LiteralColumn, RangeView, COLUMN_KIND_BITS};
use super::{cell_key, formula_error_with_entry, EvalPass};

use crate::cells::{encode_num, payload_str_id, RawCells};
use crate::convert::u32_from_usize;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, CellRange, FormulaError, Value, FORMULA_RECURSION_LIMIT, KIND_EMPTY,
    KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

#[cfg(test)]
thread_local! {
    /// The cells read into settled columns, so tests can tell that a range is
    /// read once and not once per formula.
    pub(super) static CELLS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most bytes one pass keeps of lists with formulas, their indexes
/// included. Past it, each formula reads its range alone.
const MOST_BYTES: usize = 64 << 20;
const CELL_BYTES: usize = size_of::<u8>() + size_of::<u64>();
/// The bytes of an index over a list, for each of its entries.
pub(crate) const INDEX_ENTRY_BYTES: usize = size_of::<u64>();

#[cfg(test)]
thread_local! {
    /// The limit in place of [`MOST_BYTES`], for tests that reach it.
    pub(super) static BYTE_LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(MOST_BYTES) };
}

/// The columns and the first row of settled columns.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct SettledPlace {
    sheet: SheetHandle,
    col_start: usize,
    columns: usize,
    row_start: usize,
}

/// The kinds and payloads of settled values, row after row. Ranges with the
/// same first row and columns share them, so `A$1:A5` and `A$1:A6` read the
/// first five rows once.
#[derive(Default)]
struct SettledColumns {
    kinds: Vec<u8>,
    payloads: Vec<u64>,
    text_bytes: usize,
}

impl SettledColumns {
    const fn cell_count(&self) -> usize {
        self.kinds.len()
    }

    /// Whether the values take no more room than one formula may read.
    const fn is_within_array_budget(&self) -> bool {
        let value_bytes = self.cell_count().saturating_mul(size_of::<Value>());
        value_bytes.saturating_add(self.text_bytes) <= SPILL_MAX_BYTES
    }

    /// Makes room for `cells` in all, and twice as many as now if they fit, so a
    /// range that grows by a row does not move its values each time. Gives the
    /// bytes this adds, or `None` when they pass `room`.
    fn grow(&mut self, cells: usize, room: usize) -> Option<usize> {
        let held = self.kinds.capacity().min(self.payloads.capacity());
        if cells <= held {
            return Some(0);
        }

        let most = held + room.div_euclid(CELL_BYTES);
        let target = cells.max(held * 2).min(most);
        if target < cells {
            return None;
        }
        let more = target - self.cell_count();
        self.kinds.try_reserve_exact(more).ok()?;
        self.payloads.try_reserve_exact(more).ok()?;
        Some((target - held) * CELL_BYTES)
    }

    fn truncate(&mut self, cells: usize) {
        self.kinds.truncate(cells);
        self.payloads.truncate(cells);
    }
}

struct KeptColumns {
    place: SettledPlace,
    values: Rc<SettledColumns>,
}

/// What a pass keeps of lists with formulas.
pub(crate) struct SettledStore {
    /// Sorted by place.
    kept: Vec<KeptColumns>,
    /// The bytes that `kept` and the indexes over it may still take.
    room: usize,
}

impl Default for SettledStore {
    fn default() -> Self {
        Self {
            kept: Vec::new(),
            #[cfg(not(test))]
            room: MOST_BYTES,
            #[cfg(test)]
            room: BYTE_LIMIT.with(std::cell::Cell::get),
        }
    }
}

impl SettledStore {
    fn find(&self, place: SettledPlace) -> Result<usize, usize> {
        self.kept.binary_search_by_key(&place, |kept| kept.place)
    }

    /// The values at `place`, when they reach to `cells`.
    fn get(&self, place: SettledPlace, cells: usize) -> Option<&Rc<SettledColumns>> {
        let values = &self.kept[self.find(place).ok()?].values;
        (values.cell_count() >= cells).then_some(values)
    }

    /// Takes the values at `place` out to add rows; [`Self::put`] ends that.
    fn take(&mut self, place: SettledPlace) -> Rc<SettledColumns> {
        self.find(place)
            .map(|slot| std::mem::take(&mut self.kept[slot].values))
            .unwrap_or_default()
    }

    fn put(&mut self, place: SettledPlace, values: Rc<SettledColumns>) {
        match self.find(place) {
            Ok(slot) => self.kept[slot].values = values,
            Err(_) if values.cell_count() == 0 => {}
            Err(slot) => self.kept.insert(slot, KeptColumns { place, values }),
        }
    }

    /// Counts `bytes` more, unless they pass the limit.
    pub(crate) const fn charge(&mut self, bytes: usize) -> bool {
        let fits = bytes <= self.room;
        if fits {
            self.room -= bytes;
        }
        fits
    }

    pub(crate) const fn give_back(&mut self, bytes: usize) {
        self.room += bytes;
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<KeptColumns>(self.kept.len(), self.kept.capacity());
        for KeptColumns { values, .. } in &self.kept {
            stats.add_vec::<u8>(values.kinds.len(), values.kinds.capacity());
            stats.add_vec::<u64>(values.payloads.len(), values.payloads.capacity());
        }
    }
}

/// The settled values of one range, clipped to its sheet.
pub(super) struct SettledRange {
    values: Rc<SettledColumns>,
    pub(super) rows: usize,
    pub(super) columns: usize,
}

impl SettledRange {
    /// The cells, row after row.
    pub(super) fn raw(&self) -> RawCells<'_> {
        let cells = ..self.rows * self.columns;
        RawCells {
            kinds: &self.values.kinds[cells],
            payloads: &self.values.payloads[cells],
        }
    }

    /// Where the entries of `part` stand in [`Self::raw`]: the first one, the
    /// distance between two, and their number.
    pub(super) const fn entries(&self, part: ListPart) -> (usize, usize, usize) {
        match part {
            ListPart::FirstColumn => (0, self.columns, self.rows),
            ListPart::FirstRow => (0, 1, self.columns),
            ListPart::Whole => (0, 1, self.rows * self.columns),
        }
    }

    /// The column of a range of one column, as [`RangeView::literal_columns`]
    /// gives a stored one: `None` with an error in it.
    pub(super) fn only_column(&self) -> Option<LiteralColumn<'_>> {
        let RawCells { kinds, payloads } = self.raw();
        let any_kind = kinds.iter().fold(0, |any, &kind| any | kind);
        (self.columns == 1 && any_kind & !COLUMN_KIND_BITS == 0)
            .then_some(LiteralColumn { kinds, payloads })
    }
}

impl CellStore {
    /// The values of `range` when none of them can change any more in this pass,
    /// for a range that is read more than once. `None` sends the caller to its own read,
    /// which also gives the errors of a range that is too large or not loaded.
    pub(super) fn settled_range(
        &self,
        range: CellRange,
        depth: usize,
        pass: &mut EvalPass<'_>,
    ) -> Option<SettledRange> {
        #[cfg(test)]
        if super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get) {
            return None;
        }

        if !pass.results.has_final_inputs() || depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }

        let view = RangeView::new(self, range, depth).ok()?;
        if view.is_past_edge {
            return None;
        }

        let (rows, columns) = view.shape();
        let place = SettledPlace {
            sheet: view.sheet,
            col_start: view.col_start,
            columns,
            row_start: view.row_start,
        };
        if pass
            .results
            .settled_store()
            .get(place, rows * columns)
            .is_none()
        {
            self.read_settled(&view, place, pass);
        }

        let values = pass.results.settled_store().get(place, rows * columns)?;
        values.is_within_array_budget().then(|| SettledRange {
            values: Rc::clone(values),
            rows,
            columns,
        })
    }

    /// Reads the rows of `view` that the settled columns at `place` lack. Rows
    /// from the first cell on that still waits stay for the next reader.
    #[inline(never)]
    fn read_settled(&self, view: &RangeView<'_>, place: SettledPlace, pass: &mut EvalPass<'_>) {
        if !self.is_view_loaded(view) {
            return;
        }

        let mut values = pass.results.settled_store().take(place);
        // `None` while a formula still reads a shorter part of these columns.
        if let Some(settled) = Rc::get_mut(&mut values) {
            self.extend_settled(view, settled, pass);
        }
        pass.results.settled_store().put(place, values);
    }

    /// Makes room for the rows that `settled` lacks and appends them.
    fn extend_settled(
        &self,
        view: &RangeView<'_>,
        settled: &mut SettledColumns,
        pass: &mut EvalPass<'_>,
    ) {
        let (rows, columns) = view.shape();
        let store = pass.results.settled_store();
        let Some(bytes) = settled.grow(rows * columns, store.room) else {
            return;
        };
        store.room -= bytes;

        self.append_rows(view, settled, pass);
        // The first cell still waits, so nothing is kept.
        if settled.cell_count() == 0 {
            *settled = SettledColumns::default();
            pass.results.settled_store().give_back(bytes);
        }
    }

    fn is_view_loaded(&self, view: &RangeView<'_>) -> bool {
        let (rows, columns) = view.shape();
        let cells = &view.data.cells;
        !cells.is_paged()
            || cells.range_fully_loaded(
                view.row_start,
                view.col_start,
                view.row_start + rows - 1,
                view.col_start + columns - 1,
            )
    }

    /// Appends the rows of `view`, up to the first with a cell that still waits.
    fn append_rows(&self, view: &RangeView<'_>, settled: &mut SettledColumns, pass: &EvalPass<'_>) {
        let (rows, columns) = view.shape();
        let first = settled.cell_count().div_euclid(columns);
        for row in first..rows {
            let Some(text_bytes) = self.append_row(view, row, settled, pass) else {
                settled.truncate(row * columns);
                break;
            };
            settled.text_bytes += text_bytes;
        }

        #[cfg(test)]
        {
            let read = settled.cell_count() - first * columns;
            CELLS_READ.with(|count| count.set(count.get() + read));
        }
    }

    /// Appends one row and gives the bytes of its text.
    fn append_row(
        &self,
        view: &RangeView<'_>,
        row: usize,
        settled: &mut SettledColumns,
        pass: &EvalPass<'_>,
    ) -> Option<usize> {
        let mut text_bytes = 0;
        for column in 0..view.shape().1 {
            let at = (view.row_start + row, view.col_start + column);
            let (kind, payload) = self.settled_cell(view.data, at, pass)?;
            if kind == KIND_STRING {
                let text = string_from_pool_ref(&self.strings, payload_str_id(payload));
                text_bytes += text.map_or(0, str::len);
            }
            settled.kinds.push(kind);
            settled.payloads.push(payload);
        }
        Some(text_bytes)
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
