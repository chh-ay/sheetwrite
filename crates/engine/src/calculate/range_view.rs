//! One read interface over a written range or a computed array.
//!
//! A written range stays in the sheet's column-major storage: reading one cell
//! touches only that cell, and nothing is copied until a caller asks for the
//! whole range as an `EvalMatrix`.

use std::ops::Range;
use std::rc::Rc;

use crate::convert::u32_from_usize;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::payload_str_id;
use crate::sheet::cells::RawCells;
use crate::sheet::row_visibility::HiddenRowCursor;
use crate::sheet::sheet_handle::SheetHandle;
use crate::sheet::SheetData;
use crate::store::CellStore;
use crate::value::types::CellRange;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;
use crate::value::types::StringStorage;
use crate::value::types::Value;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_FORMULA;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;
use crate::value::types::LITERAL_KIND_BITS;

use super::cells::{
    text_length, Cells, CellsBuilder, ColumnValues, RowGroup, TailRow, BLOCK_ROWS, SHORT_CELLS,
};
use super::clipped_range::ClippedRange;
use super::matrix::{EvalMatrix, SPILL_MAX_BYTES};
use super::paired_sums::{PairTotals, PairedSums};
use super::preview_limits::{self, RangeRead};
use super::range_blocks::{Blocks, RangeBlocks, SingleCells};
use super::shape::Extent;
use super::{not_loaded, string_from_pool_ref, EvalAt, EvalPass, LiteralSources};

/// The kinds a literal column may hold: every literal kind but a typed error.
/// A column with an error takes the cell cursor, which returns the error, so
/// the column kernels' item loops need no error branch.
const COLUMN_KIND_BITS: u8 = LITERAL_KIND_BITS & !KIND_ERROR;

/// A written range clipped to its sheet's rows and columns.
pub(super) struct RangeView<'a> {
    pub(super) store: &'a CellStore,
    pub(super) data: &'a SheetData,
    pub(super) sheet: SheetHandle,
    pub(super) row_start: usize,
    pub(super) col_start: usize,
    rows: usize,
    columns: usize,
    /// No cell of the view is stored; see [`ClippedRange`]. Every read answers
    /// this before it looks for a cell.
    pub(super) is_past_edge: bool,
    pub(super) depth: usize,
}

/// Dense literal cells, as one row slice of kinds and payloads per column.
pub(super) struct LiteralColumns<'a> {
    pub(super) columns: Vec<LiteralColumn<'a>>,
}

/// One column of a literal range: kind bytes and payloads, row by row.
#[derive(Clone, Copy)]
pub(super) struct LiteralColumn<'a> {
    pub(super) kinds: &'a [u8],
    pub(super) payloads: &'a [u64],
}

impl LiteralColumn<'_> {
    /// The column cut to its first `rows` rows, when it has them.
    pub(super) fn first_rows(self, rows: usize) -> Option<Self> {
        Some(Self {
            kinds: self.kinds.get(..rows)?,
            payloads: self.payloads.get(..rows)?,
        })
    }
}

impl<'a> RangeView<'a> {
    /// Clips `range` to the sheet. A missing sheet or a range that starts
    /// outside it is `#REF!`, and a range over the array shape limit is
    /// `#NUM!`. No cell is read.
    pub(super) fn new(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let view = Self::clipped(store, range, depth)?;
        EvalMatrix::validate_reference_shape(view.rows, view.columns)?;
        Ok(view)
    }

    /// Clips `range` to the sheet without a size limit, for readers that
    /// apply their own. A missing sheet is `#REF!`. No cell is read.
    pub(super) fn clipped(
        store: &'a CellStore,
        range: CellRange,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        let sheet = range.sheet;
        let data = store.sheets.get(sheet.index()).ok_or(FormulaError::Ref)?;
        let ClippedRange {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
        } = ClippedRange::of(store, range)?;

        Ok(Self {
            store,
            data,
            sheet,
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
            depth,
        })
    }

    /// The number of rows and columns after clipping.
    pub(super) const fn shape(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    /// Borrows literal kind/payload columns without copying text or numbers.
    /// Formula, typed error, spill, paged and depth-limited reads use the cell
    /// cursor instead.
    pub(super) fn literal_columns(&self) -> Option<LiteralColumns<'a>> {
        self.literal_sources()?;

        #[cfg(test)]
        if super::range_reader::LITERAL_COLUMNS_OFF.with(std::cell::Cell::get) {
            return None;
        }

        let rows = self.row_start..self.row_start + self.rows;
        let mut columns = Vec::new();
        columns.try_reserve_exact(self.columns).ok()?;

        for column in self.col_start..self.col_start + self.columns {
            let dense = self.data.cells.dense_column(column)?;
            let RawCells {
                kinds: column_kinds,
                payloads,
            } = dense.raw_slices();
            let kinds = column_kinds.get(rows.clone())?;

            // One OR over the column decides it without a branch per cell; see
            // `COLUMN_KIND_BITS`.
            if kinds.iter().fold(0, |any, &kind| any | kind) & !COLUMN_KIND_BITS != 0 {
                return None;
            }

            columns.push(LiteralColumn {
                kinds,
                payloads: payloads.get(rows.clone())?,
            });
        }

        Some(LiteralColumns { columns })
    }

    /// The value of the cell at a zero-based `row` and `column` of the view:
    /// `#REF!` outside it, `#GETTING_DATA` when its page isn't loaded.
    pub(super) fn cell(&self, row: usize, column: usize, pass: &mut EvalPass<'_>) -> Value {
        if row >= self.rows || column >= self.columns {
            return Value::Error(FormulaError::Ref);
        }

        if let Err(error) = preview_limits::cell() {
            return Value::Error(error);
        }

        if self.is_past_edge {
            return Value::Blank;
        }

        let sheet_row = self.row_start + row;
        let sheet_col = self.col_start + column;
        if !self.data.cells.is_loaded(sheet_row, sheet_col) {
            return Value::Error(not_loaded::unread_cell());
        }

        let literals = LiteralSources::new(self.data, self.depth);
        self.loaded_value(literals, sheet_row, sheet_col, pass)
    }

    /// The dense literal sources of the sheet, when the view has cells there.
    fn literal_sources(&self) -> Option<LiteralSources<'a>> {
        if self.is_past_edge {
            return None;
        }

        LiteralSources::new(self.data, self.depth)
    }

    /// The value of a loaded cell at a sheet `row` and `column`: its literal
    /// when `literals` holds one, otherwise its evaluated formula.
    #[inline]
    fn loaded_value(
        &self,
        literals: Option<LiteralSources<'_>>,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Value {
        let index = self.data.cells.index(row, column);
        let literal = literals.and_then(|sources| sources.value_at(&self.store.strings, index));
        match literal {
            Some(value) => value,
            None => self
                .store
                .eval_at(EvalAt::new(self.sheet, self.depth + 1), row, column, pass),
        }
    }

    /// Reads every cell in row-major order into `sink`, as a function that
    /// reads only the numbers of a range sees it. The first unloaded cell is
    /// `#GETTING_DATA`, and the first error `sink` doesn't keep stops the walk,
    /// including the literal errors of [`literal_number`].
    pub(super) fn scan_numbers(
        &self,
        pass: &mut EvalPass<'_>,
        sink: &mut impl NumberSink,
    ) -> Result<(), FormulaError> {
        self.charge_preview(RangeRead::Typed)?;

        if self.is_past_edge {
            for _ in 0..self.rows * self.columns {
                sink.skipped();
            }
            return Ok(());
        }

        if let Some(literals) = LiteralSources::new(self.data, self.depth) {
            return self.scan_dense_numbers(literals, pass, sink);
        }

        for row in self.row_start..self.row_start + self.rows {
            for column in self.col_start..self.col_start + self.columns {
                self.check_loaded(row, column)?;
                self.scan_computed(row, column, pass, sink)?;
            }
        }
        Ok(())
    }

    /// `#GETTING_DATA` when the cell at (`row`, `column`) isn't loaded.
    #[inline]
    fn check_loaded(&self, row: usize, column: usize) -> Result<(), FormulaError> {
        if self.data.cells.is_loaded(row, column) {
            Ok(())
        } else {
            Err(not_loaded::unread_cell())
        }
    }

    /// [`Self::scan_numbers`] over dense storage, which is always loaded:
    /// literal cells are read from their kind byte and payload.
    fn scan_dense_numbers(
        &self,
        literals: LiteralSources<'_>,
        pass: &mut EvalPass<'_>,
        sink: &mut impl NumberSink,
    ) -> Result<(), FormulaError> {
        let RawCells { kinds, payloads } = literals.sources.raw();
        for row in self.row_start..self.row_start + self.rows {
            for column in self.col_start..self.col_start + self.columns {
                let index = self.data.cells.index(row, column);
                match literal_number(&self.store.strings, kinds, payloads, index) {
                    Some(Ok(Some(number))) => sink.number(number),
                    Some(Ok(None)) => sink.skipped(),
                    Some(Err(error)) => sink.error(error)?,
                    None => self.scan_computed(row, column, pass, sink)?,
                }
            }
        }
        Ok(())
    }

    /// The sheet row and column of each cell, in row-major order.
    fn cells(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (self.row_start..self.row_start + self.rows).flat_map(move |row| {
            (self.col_start..self.col_start + self.columns).map(move |column| (row, column))
        })
    }

    /// The sums of the cells of this view paired with those of `other` in
    /// row-major order, read in place, as [`PairedSums::of`] gives them with
    /// this view as `ys`. `None`, before any cell is evaluated, when either
    /// view isn't dense, holds one cell or a formula, or when they differ in
    /// size; the preview charge of the two views is then put back, since the
    /// reader that takes over charges them itself.
    pub(super) fn literal_pair_sums(&self, other: &Self) -> Option<FormulaResult<PairedSums>> {
        let cells = self.rows * self.columns;
        if cells == 1 || cells != other.rows * other.columns {
            return None;
        }
        let charged = preview_limits::checkpoint();
        if let Err(error) = self
            .charge_preview(RangeRead::Typed)
            .and_then(|()| other.charge_preview(RangeRead::Typed))
        {
            return Some(Err(error));
        }
        let sums = self.add_literal_pairs(other);
        if sums.is_none() {
            preview_limits::rewind(charged);
        }
        sums
    }

    /// [`Self::literal_pair_sums`] after the charge.
    fn add_literal_pairs(&self, other: &Self) -> Option<FormulaResult<PairedSums>> {
        if let Some(sums) = self.number_column_sums(other) {
            return Some(sums);
        }
        let mut totals = PairTotals::default();
        let read = self.visit_literal_pairs(other, |y_value, x_value| {
            totals.add(x_value, y_value);
        })?;
        let mut sums = match read.and_then(|()| totals.means()) {
            Ok(sums) => sums,
            Err(error) => return Some(Err(error)),
        };

        let read = self.visit_literal_pairs(other, |y_value, x_value| {
            sums.add(x_value, y_value);
        })?;
        Some(read.map(|()| sums))
    }

    /// [`Self::add_literal_pairs`] for the usual call, two single columns of
    /// typed numbers: both passes run over the column slices. `None` for any
    /// other views, and when a total isn't finite: the general read tells a
    /// cell that isn't finite, an error, from a total that grew too large.
    fn number_column_sums(&self, other: &Self) -> Option<FormulaResult<PairedSums>> {
        let ys = self.number_column()?;
        let xs = other.number_column()?;

        let mut totals = PairTotals::default();
        for (&y_value, &x_value) in ys.iter().zip(xs) {
            totals.add(payload_num(x_value), payload_num(y_value));
        }

        if !totals.are_finite() {
            return None;
        }

        Some(totals.means().map(|mut sums| {
            for (&y_value, &x_value) in ys.iter().zip(xs) {
                sums.add(payload_num(x_value), payload_num(y_value));
            }
            sums
        }))
    }

    /// The payloads of a view of one dense column where every cell is a typed
    /// number.
    fn number_column(&self) -> Option<&'a [u64]> {
        self.literal_sources()?;
        if self.columns != 1 {
            return None;
        }

        let rows = self.row_start..self.row_start + self.rows;
        let RawCells { kinds, payloads } =
            self.data.cells.dense_column(self.col_start)?.raw_slices();
        let all_numbers = kinds
            .get(rows.clone())?
            .iter()
            .fold(0, |other, &kind| other | (kind ^ KIND_NUMBER))
            == 0;

        payloads.get(rows).filter(|_| all_numbers)
    }

    /// Gives `visit` the numbers of each pair of numbers, up to the first
    /// error. `None` at a cell that holds a formula, or without dense cells.
    fn visit_literal_pairs(
        &self,
        other: &Self,
        mut visit: impl FnMut(f64, f64),
    ) -> Option<Result<(), FormulaError>> {
        let RawCells {
            kinds: left_kinds,
            payloads: left_payloads,
        } = self.literal_sources()?.sources.raw();
        let RawCells {
            kinds: right_kinds,
            payloads: right_payloads,
        } = other.literal_sources()?.sources.raw();
        let strings = &self.store.strings;

        for ((left_row, left_col), (right_row, right_col)) in self.cells().zip(other.cells()) {
            let left_index = self.data.cells.index(left_row, left_col);
            let left = literal_number(strings, left_kinds, left_payloads, left_index)?;
            let right_index = other.data.cells.index(right_row, right_col);
            let right = literal_number(strings, right_kinds, right_payloads, right_index)?;

            match (left, right) {
                (Err(error), _) | (_, Err(error)) => return Some(Err(error)),
                (Ok(Some(left_number)), Ok(Some(right_number))) => {
                    visit(left_number, right_number);
                }
                (Ok(_), Ok(_)) => {}
            }
        }
        Some(Ok(()))
    }

    /// One loaded cell without a literal source: blank, or a formula or
    /// spill result.
    fn scan_computed(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
        sink: &mut impl NumberSink,
    ) -> Result<(), FormulaError> {
        let index = self.data.cells.index(row, column);
        let literal = LiteralSources::new(self.data, self.depth)
            .and_then(|sources| sources.value_at(&self.store.strings, index));
        let value = match literal {
            Some(value) => value,
            None if self.data.cells.kind_at(index) == KIND_EMPTY => Value::Blank,
            None => self
                .store
                .eval_at(EvalAt::new(self.sheet, self.depth + 1), row, column, pass),
        };
        match value {
            Value::Number(number) => sink.number(number),
            Value::Error(error) => return sink.error(error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => sink.skipped(),
        }
        Ok(())
    }

    /// Reads the cells in row-major order into `sink`, as SUBTOTAL reads a
    /// reference: rows that `hidden` skips and formula cells for which
    /// `skips_formula` holds are left out unread. The first unloaded cell is
    /// `#GETTING_DATA`, and the first error stops the walk, including the literal
    /// errors of [`literal_number`].
    pub(super) fn scan_visible(
        &self,
        hidden: &mut HiddenRowCursor,
        skips_formula: impl Fn(usize, usize) -> bool,
        pass: &mut EvalPass<'_>,
        sink: &mut impl CellSink,
    ) -> Result<(), FormulaError> {
        self.charge_preview(RangeRead::Typed)?;
        if self.is_past_edge {
            return Ok(());
        }

        let literals =
            LiteralSources::new(self.data, self.depth).map(|sources| sources.sources.raw());
        let (cells, strings) = (&self.data.cells, &self.store.strings);
        for row in self.row_start..self.row_start + self.rows {
            if hidden.skips(row as u32) {
                continue;
            }

            for column in self.col_start..self.col_start + self.columns {
                self.check_loaded(row, column)?;
                let index = cells.index(row, column);
                let literal = literals.and_then(|raw| kind_and_number(strings, raw, index));
                match literal {
                    Some(cell) => scan_visible_literal(cell, sink),
                    None if skips_formula(row, column) => Ok(()),
                    None => self.scan_visible_formula(row, column, pass, sink),
                }?;
            }
        }
        Ok(())
    }

    /// Evaluates the cell at (`row`, `column`), which is not a dense literal,
    /// into `sink`, for [`Self::scan_visible`]. An empty cell adds nothing.
    fn scan_visible_formula(
        &self,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
        sink: &mut impl CellSink,
    ) -> Result<(), FormulaError> {
        if self.data.cells.kind_at(self.data.cells.index(row, column)) == KIND_EMPTY {
            return Ok(());
        }
        let at = EvalAt::new(self.sheet, self.depth + 1);
        match self.store.eval_at(at, row, column, pass) {
            Value::Number(number) => sink.number(number),
            Value::Error(error) => sink.error(error)?,
            Value::Text(_) | Value::Bool(_) => sink.other(),
            Value::Blank => {}
        }
        Ok(())
    }

    /// The view as an array of `size`, empty where the sheet stores no cell.
    /// Fails with `#NUM!` when the values and their stored text exceed the array
    /// byte budget, and with `#GETTING_DATA` when any cell isn't loaded.
    #[inline(never)]
    pub(super) fn materialize(
        &self,
        size: Extent,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        if self.is_past_edge {
            return Ok(Cells::empty(size).into());
        }

        let stored = self.rows * self.columns;
        self.charge_preview(RangeRead::Cells)?;
        preview_limits::array(stored)?;
        self.check_text_budget(stored)?;
        let total = size.cells();

        let literals = LiteralSources::new(self.data, self.depth);
        if total == 1 {
            self.check_loaded(self.row_start, self.col_start)?;
            let value = self.loaded_value(literals, self.row_start, self.col_start, pass);
            return Ok(Cells::one(value).into());
        }
        if size.rows == 1 || total <= SHORT_CELLS {
            let values = self.short_values(size, literals, pass)?;
            return Ok(EvalMatrix::new(size.rows, size.columns, values));
        }

        let blocks = RangeBlocks::open_charged(self.store, self.stored_range(), self.depth)?;
        let mut cells = CellsBuilder::new(size);
        for first in (0..self.rows).step_by(BLOCK_ROWS) {
            let count = BLOCK_ROWS.min(self.rows - first);
            let mut columns = self.copied_columns(&blocks, first..first + count, pass)?;
            if self.columns < size.columns {
                // It stands for all columns after it.
                columns.push(std::iter::repeat_n(Value::Blank, count).collect());
            }
            cells.push_columns(columns, count);
        }
        cells.push_tail(TailRow::Empty, size.rows - self.rows);
        Ok(cells.finish().into())
    }

    /// The values of a short array of `size`, row by row.
    fn short_values(
        &self,
        size: Extent,
        literals: Option<LiteralSources<'_>>,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<Value>, FormulaError> {
        let mut values = Vec::with_capacity(size.cells());
        for row in self.row_start..self.row_start + self.rows {
            for column in self.col_start..self.col_start + self.columns {
                values.push(self.short_value(literals, row, column, pass)?);
            }
            values.resize(values.len() + size.columns - self.columns, Value::Blank);
        }
        values.resize(size.cells(), Value::Blank);
        Ok(values)
    }

    #[inline]
    fn short_value(
        &self,
        literals: Option<LiteralSources<'_>>,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        // Most cells are numbers, and a sheet with literals is loaded.
        if let Some(found) = literals {
            let RawCells { kinds, payloads } = found.sources.raw();
            let index = self.data.cells.index(row, column);
            if kinds[index] == KIND_NUMBER {
                return Ok(Value::number(payload_num(payloads[index])));
            }
        } else {
            self.check_loaded(row, column)?;
        }
        Ok(self.loaded_value(literals, row, column, pass))
    }

    /// The cells of the view, without the empty ones that the sheet doesn't store.
    fn stored_range(&self) -> CellRange {
        CellRange::new(
            self.sheet,
            u32_from_usize(self.row_start),
            u32_from_usize(self.col_start),
            u32_from_usize(self.row_start + self.rows - 1),
            u32_from_usize(self.col_start + self.columns - 1),
        )
    }

    /// `rows` of `blocks` in each of the view's columns. When a formula there
    /// isn't calculated yet, all of them are read row by row.
    fn copied_columns(
        &self,
        blocks: &RangeBlocks<'_>,
        rows: Range<usize>,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<ColumnValues>, FormulaError> {
        let mut columns = Vec::with_capacity(self.columns);
        for column in 0..self.columns {
            let mut room = None;
            let Some(found) = blocks.column(column, rows.clone(), &mut room, pass) else {
                break;
            };
            columns.push(ColumnValues::copied(found, rows.len()));
        }
        if columns.len() == self.columns {
            return Ok(columns);
        }

        columns.clear();
        columns.resize_with(self.columns, || ColumnValues::with_capacity(rows.len()));
        for row in rows {
            for (column, values) in columns.iter_mut().enumerate() {
                values.push(blocks.cell(row, column, pass)?);
            }
        }
        Ok(columns)
    }

    /// Charges one whole read of the view against a result preview's limits.
    pub(super) fn charge_preview(&self, read: RangeRead) -> Result<(), FormulaError> {
        if self.is_past_edge {
            return Ok(());
        }

        preview_limits::range(
            self.data,
            (self.row_start, self.col_start),
            (self.rows, self.columns),
            read,
        )
    }

    /// Charges `cells` values plus the text stored in the view against the
    /// array byte budget.
    fn check_text_budget(&self, cells: usize) -> Result<(), FormulaError> {
        let mut bytes = cells
            .checked_mul(size_of::<Value>())
            .ok_or(FormulaError::Num)?;
        let cells = &self.data.cells;
        let rows = self.row_start..self.row_start + self.rows;
        let texts = (self.col_start..self.col_start + self.columns)
            .flat_map(|column| rows.clone().map(move |row| cells.index(row, column)))
            .filter(|&index| matches!(cells.kind_at(index), KIND_STRING | KIND_FORMULA))
            .filter_map(|index| string_from_pool_ref(&self.store.strings, cells.str_id_at(index)));
        for text in texts {
            bytes = bytes.checked_add(text.len()).ok_or(FormulaError::Num)?;
            if bytes > SPILL_MAX_BYTES {
                return Err(FormulaError::Num);
            }
        }
        Ok(())
    }
}

/// The dense cell at `index` as a [`NumberCell`], with its kind byte, when
/// it is a literal.
#[inline]
fn kind_and_number(
    strings: &StringStorage,
    RawCells { kinds, payloads }: RawCells<'_>,
    index: usize,
) -> Option<LiteralCell> {
    literal_number(strings, kinds, payloads, index)
        .map(|number| (number, kinds.get(index).copied()))
}

/// A dense literal cell, with its kind byte, into `sink`, for
/// [`RangeView::scan_visible`]. A blank adds nothing.
fn scan_visible_literal(
    (cell, kind): LiteralCell,
    sink: &mut impl CellSink,
) -> Result<(), FormulaError> {
    match (cell?, kind) {
        (Some(number), _) => sink.number(number),
        (None, Some(KIND_EMPTY)) => {}
        (None, _) => sink.other(),
    }
    Ok(())
}

/// A dense literal cell as a [`NumberCell`], with its kind byte.
type LiteralCell = (NumberCell, Option<u8>);

/// A cell as a function that reads only numbers sees it: its number, `None`
/// for text, a logical value or a blank, or the error that stops the read.
type NumberCell = Result<Option<f64>, FormulaError>;

/// A dense cell as a [`NumberCell`]. A number that isn't finite is `#NUM!`,
/// and text missing from the string pool or an index outside the arrays is
/// `#REF!`. `None` for a formula or spill cell, which needs evaluating.
#[inline]
fn literal_number(
    strings: &StringStorage,
    kinds: &[u8],
    payloads: &[u64],
    index: usize,
) -> Option<NumberCell> {
    let (Some(&kind), Some(&payload)) = (kinds.get(index), payloads.get(index)) else {
        return Some(Err(FormulaError::Ref));
    };
    Some(match kind {
        KIND_NUMBER => {
            let number = payload_num(payload);
            if number.is_finite() {
                Ok(Some(number))
            } else {
                Err(FormulaError::Num)
            }
        }
        KIND_STRING => string_from_pool_ref(strings, payload_str_id(payload))
            .map_or(Err(FormulaError::Ref), |_| Ok(None)),
        KIND_BOOL | KIND_EMPTY => Ok(None),
        _ => return None,
    })
}

/// Receives the cells of a range as a function that reads only numbers sees
/// them.
pub(super) trait NumberSink {
    /// A cell holding `number`, which a formula may have left non-finite.
    fn number(&mut self, number: f64);

    /// A cell holding text, a logical value or nothing.
    fn skipped(&mut self);

    /// A cell holding an error: the result, unless the sink keeps errors in
    /// their place, as a paired list does.
    fn error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        Err(error)
    }
}

/// Receives the cells of a range as SUBTOTAL reads them. Blank cells reach
/// neither method.
pub(super) trait CellSink {
    /// A cell holding `number`, which a formula may have left non-finite.
    fn number(&mut self, number: f64);

    /// A cell holding text or a logical value.
    fn other(&mut self);

    /// A cell holding an error: the result, unless the sink counts errors
    /// (SUBTOTAL's COUNT skips them and its COUNTA counts them).
    fn error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        Err(error)
    }
}

/// Which rows of an array's base a row step keeps, in output order. FILTER,
/// SORT, UNIQUE, TAKE, DROP and CHOOSEROWS pick rows instead of copying them;
/// a step that reads another step's rows composes the two sets, so a chain of
/// steps keeps one base and one set.
#[derive(Debug)]
enum RowSet {
    /// Consecutive base rows from `start`; the array keeps how many.
    Span { start: usize },
    /// Base rows in output order. The array can keep more than are listed: the
    /// last one fills it up.
    List(Vec<u32>),
}

/// The values under picked rows: a matrix a function computed, or values
/// shared with the formula tree (an array constant).
enum BaseValues {
    Computed(Rc<EvalMatrix>),
    Constant(Rc<[Value]>),
}

/// Rows of one base, in output order.
pub(super) struct BaseRows {
    values: BaseValues,
    rows: RowSet,
    /// The number of rows `rows` keeps and the width of `values`.
    len: usize,
    columns: usize,
}

impl BaseRows {
    fn every_row(matrix: Rc<EvalMatrix>) -> Box<Self> {
        let Extent { rows, columns } = matrix.cells().size();
        Box::new(Self {
            values: BaseValues::Computed(matrix),
            rows: RowSet::Span { start: 0 },
            len: rows,
            columns,
        })
    }

    /// The base row of output row `row`, which must be below `len`.
    fn base_row(&self, row: usize) -> usize {
        match &self.rows {
            RowSet::Span { start } => start + row,
            RowSet::List(rows) => rows[row.min(rows.len() - 1)] as usize,
        }
    }

    fn reader(&self) -> RowReader<'_> {
        let values = match &self.values {
            BaseValues::Computed(matrix) => RowValues::of(matrix),
            BaseValues::Constant(values) => RowValues::Shared(values),
        };
        let (start, list) = match &self.rows {
            RowSet::Span { start } => (*start, None),
            RowSet::List(list) => (0, Some(list.as_slice())),
        };
        RowReader {
            values,
            start,
            list,
            len: self.len,
            columns: self.columns,
        }
    }
}

/// Rows of computed or shared values, in output order: what a row step
/// returns and what the next row step reads. A spill reads a matrix instead,
/// through `eval_dynamic_array`. It borrows no sheet. A whole computed matrix
/// stays a matrix, so passing one costs what passing the matrix does; picked
/// rows and shared constants keep their base behind one box.
pub(super) enum ValueRows {
    Matrix(EvalMatrix),
    Rows(Box<BaseRows>),
}

#[derive(Clone, Copy)]
enum RowValues<'a> {
    Matrix(&'a EvalMatrix),
    Shared(&'a [Value]),
}

impl<'a> RowValues<'a> {
    /// A short matrix is a list already.
    fn of(matrix: &'a EvalMatrix) -> Self {
        matrix
            .cells()
            .short_values()
            .map_or(Self::Matrix(matrix), Self::Shared)
    }
}

/// [`ValueRows`] borrowed for lookups in a loop, with its row set resolved
/// once: the base values, and either the first base row or the base rows.
#[derive(Clone, Copy)]
pub(super) struct RowReader<'a> {
    values: RowValues<'a>,
    start: usize,
    list: Option<&'a [u32]>,
    len: usize,
    columns: usize,
}

impl RowReader<'_> {
    /// The value at a zero-based `row` and `column`, or `None` outside the array.
    #[inline]
    pub(super) fn value(&self, row: usize, column: usize) -> Option<Value> {
        if row >= self.len || column >= self.columns {
            return None;
        }

        let base = match self.list {
            Some(list) => list[row.min(list.len() - 1)] as usize,
            None => self.start + row,
        };
        match self.values {
            RowValues::Matrix(matrix) => Some(matrix.value(base, column)),
            RowValues::Shared(values) => values.get(base * self.columns + column).cloned(),
        }
    }

    /// The values of output row `row`, which must be below the row count.
    pub(super) fn row(&self, row: usize) -> impl Iterator<Item = Value> + '_ {
        (0..self.columns).map(move |column| self.value(row, column).unwrap_or(Value::Blank))
    }
}

impl ValueRows {
    /// Every row of a computed matrix.
    pub(super) const fn matrix(matrix: EvalMatrix) -> Self {
        Self::Matrix(matrix)
    }

    /// Every row of a matrix that others read, too.
    pub(super) fn shared(matrix: Rc<EvalMatrix>) -> Self {
        Self::Rows(BaseRows::every_row(matrix))
    }

    /// Every row of `values`, shared with the formula tree, `columns` per row.
    pub(super) fn constant(rows: usize, columns: usize, values: Rc<[Value]>) -> Self {
        Self::Rows(Box::new(BaseRows {
            values: BaseValues::Constant(values),
            rows: RowSet::Span { start: 0 },
            len: rows,
            columns,
        }))
    }

    pub(super) fn shape(&self) -> (usize, usize) {
        match self {
            Self::Matrix(matrix) => (matrix.rows, matrix.columns),
            Self::Rows(base) => (base.len, base.columns),
        }
    }

    /// The matrix whose rows these all are, in its order.
    pub(super) fn whole_matrix(&self) -> Option<&EvalMatrix> {
        match self {
            Self::Matrix(matrix) => Some(matrix),
            Self::Rows(base) => match (&base.values, &base.rows) {
                (BaseValues::Computed(matrix), RowSet::Span { start: 0 })
                    if base.len == matrix.rows =>
                {
                    Some(matrix)
                }
                _ => None,
            },
        }
    }

    pub(super) fn extent(&self) -> Extent {
        let (rows, columns) = self.shape();
        Extent { rows, columns }
    }

    /// A copy of these `columns`, in their order.
    pub(super) fn with_columns(self, columns: &[usize]) -> Self {
        let matrix = self.into_matrix();
        Self::Matrix(matrix.cells().part(0..matrix.rows, columns).into())
    }

    pub(super) fn reader(&self) -> RowReader<'_> {
        match self {
            Self::Matrix(matrix) => RowReader {
                values: RowValues::of(matrix),
                start: 0,
                list: None,
                len: matrix.rows,
                columns: matrix.columns,
            },
            Self::Rows(base) => base.reader(),
        }
    }

    /// [`RowReader::value`] through a new reader on each call.
    pub(super) fn value(&self, row: usize, column: usize) -> Option<Value> {
        self.reader().value(row, column)
    }

    /// This array's rows over their base, boxed once.
    fn into_base(self) -> Box<BaseRows> {
        match self {
            Self::Matrix(matrix) => BaseRows::every_row(Rc::new(matrix)),
            Self::Rows(base) => base,
        }
    }

    /// Whether the array holds a row once for many; see [`Self::row_groups`].
    pub(super) fn repeats_rows(&self) -> bool {
        let base = match self {
            Self::Matrix(matrix) => return matrix.cells().repeats_rows(),
            Self::Rows(base) => base,
        };
        match (&base.values, &base.rows) {
            (_, RowSet::List(list)) => list.len() < base.len,
            (BaseValues::Computed(matrix), RowSet::Span { .. }) => matrix.cells().repeats_rows(),
            (BaseValues::Constant(_), RowSet::Span { .. }) => false,
        }
    }

    /// The `rows` of this array, in that order, without copying them. Each must
    /// be below the array's row count.
    #[must_use]
    pub(super) fn pick_rows(self, mut rows: Vec<u32>) -> Self {
        let mut base = self.into_base();
        for row in &mut rows {
            *row = base.base_row(*row as usize) as u32;
        }
        base.len = rows.len();
        base.rows = RowSet::List(rows);
        Self::Rows(base)
    }

    /// The rows of this array as groups that show the same.
    pub(super) fn row_groups(&self) -> Vec<RowGroup> {
        let base = match self {
            Self::Matrix(matrix) => return matrix.cells().row_groups(0..matrix.rows),
            Self::Rows(base) => base,
        };

        match (&base.values, &base.rows) {
            (BaseValues::Computed(matrix), RowSet::Span { start }) => {
                let mut groups = matrix.cells().row_groups(*start..start + base.len);
                for group in &mut groups {
                    group.first -= *start as u32;
                }
                groups
            }
            (_, rows) => {
                let written = match rows {
                    RowSet::Span { .. } => base.len,
                    RowSet::List(list) => list.len(),
                };
                let mut groups: Vec<RowGroup> = (0..written).map(RowGroup::one).collect();
                if let Some(last) = groups.last_mut() {
                    last.count += (base.len - written) as u32;
                }
                groups
            }
        }
    }

    /// The rows `picked` of this array, in that order, without copying them.
    /// Each must be below the array's row count.
    #[must_use]
    pub(super) fn pick(self, picked: &[RowGroup]) -> Self {
        let mut base = self.into_base();
        let mut list: Vec<u32> = Vec::new();
        let mut length = 0;
        for &RowGroup { first, count } in picked {
            // Only the last group stays one row; those before it are listed.
            if let Some(&last) = list.last() {
                list.resize(length, last);
            }
            list.push(base.base_row(first as usize) as u32);
            length += count as usize;
        }
        base.len = length;
        base.rows = RowSet::List(list);
        Self::Rows(base)
    }

    /// The `len` rows from `start` of this array, without copying them.
    #[must_use]
    pub(super) fn span(self, start: usize, length: usize) -> Self {
        let mut base = self.into_base();
        base.rows = match std::mem::replace(&mut base.rows, RowSet::Span { start: 0 }) {
            RowSet::Span { start: first } => RowSet::Span {
                start: first + start,
            },
            RowSet::List(mut list) => {
                list.truncate(start + length);
                list.drain(..start.min(list.len() - 1));
                RowSet::List(list)
            }
        };
        base.len = length;
        Self::Rows(base)
    }

    /// [`EvalMatrix::validate_copies`] for the rows this array keeps: `#NUM!`
    /// when `copies` copies of their values and text pass the array byte
    /// budget. Rows it leaves out are not counted, since no step copies them.
    pub(super) fn validate_copies(&self, copies: usize) -> Result<(), FormulaError> {
        let base = match self {
            Self::Matrix(matrix) => return matrix.validate_copies(copies),
            Self::Rows(base) => base,
        };
        let written = match (&base.values, &base.rows) {
            // No more than the whole matrix.
            (BaseValues::Computed(matrix), RowSet::Span { .. }) => {
                return matrix.validate_copies(copies)
            }
            (BaseValues::Constant(_), RowSet::Span { .. }) => base.len,
            (_, RowSet::List(list)) => list.len(),
        };

        let reader = self.reader();
        let mut bytes = (written * base.columns)
            .checked_mul(size_of::<Value>())
            .ok_or(FormulaError::Num)?;
        let has_texts = match &base.values {
            BaseValues::Computed(matrix) => matrix.cells().text_bytes() > 0,
            BaseValues::Constant(_) => true,
        };
        let counted = if has_texts { written } else { 0 };
        for row in 0..counted {
            let texts: usize = reader.row(row).map(|value| text_length(&value)).sum();
            bytes = bytes.checked_add(texts).ok_or(FormulaError::Num)?;
        }

        if bytes
            .checked_mul(copies)
            .is_none_or(|total| total > SPILL_MAX_BYTES)
        {
            return Err(FormulaError::Num);
        }
        Ok(())
    }

    /// The rows this array keeps as one matrix. A whole computed matrix moves
    /// out without a copy; picked rows are copied once.
    pub(super) fn into_matrix(self) -> EvalMatrix {
        match self {
            Self::Matrix(matrix) => matrix,
            Self::Rows(base) => {
                let written = match (&base.values, &base.rows) {
                    (BaseValues::Computed(matrix), RowSet::Span { start }) => {
                        let columns: Vec<usize> = (0..base.columns).collect();
                        let rows = *start..start + base.len;
                        return matrix.cells().part(rows, &columns).into();
                    }
                    (BaseValues::Computed(matrix), RowSet::List(list)) => {
                        let size = Extent {
                            rows: base.len,
                            columns: base.columns,
                        };
                        return matrix.cells().picked(list, size).into();
                    }
                    (BaseValues::Constant(_), RowSet::Span { .. }) => base.len,
                    (BaseValues::Constant(_), RowSet::List(list)) => list.len(),
                };

                let reader = base.reader();
                let mut values = Vec::with_capacity(written * base.columns);
                for row in 0..written {
                    values.extend(reader.row(row));
                }
                let size = Extent {
                    rows: base.len,
                    columns: base.columns,
                };
                Cells::with_repeated_end(size, values).into()
            }
        }
    }
}
