//! Matrix values and AST-to-range conversion helpers.

use crate::calc::{ArrayLiteral, Ast, Func, NameUse, SHEET_COLS, SHEET_ROWS};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_slots::{FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellKey, CellRange, FormulaError, FormulaResult, Value};

use super::cells::Cells;
use super::place::{placed_cell, placed_range};
use super::shape::Extent;
use super::{range_view, EvalPass};

use super::preview_limits;
use std::cell::Cell;

thread_local! {
    /// `[current matrix bytes, peak matrix bytes, matrix allocations]`.
    static MATRIX_RESOURCE_STATS: Cell<[u64; 3]> = const { Cell::new([0, 0, 0]) };

    static MATRIX_CELLS_BUILT: Cell<usize> = const { Cell::new(0) };
}

/// The matrix cells `build` allocates, with its result.
pub(super) fn count_cells_built<T>(build: impl FnOnce() -> T) -> (T, usize) {
    let before = MATRIX_CELLS_BUILT.get();
    let built = build();
    (built, MATRIX_CELLS_BUILT.get().wrapping_sub(before))
}

pub(crate) fn matrix_resource_stats() -> [u64; 3] {
    MATRIX_RESOURCE_STATS.with(Cell::get)
}

pub(crate) fn reset_matrix_resource_stats() {
    MATRIX_RESOURCE_STATS.with(|stats| {
        let current = stats.get()[0];
        stats.set([current, current, 0]);
    });
}
pub(super) const SPILL_MAX_ROWS: usize = usize_from_u32(SHEET_ROWS);
pub(super) const SPILL_MAX_COLS: usize = usize_from_u32(SHEET_COLS);
/// One full column, so a formula can spill down a whole sheet.
pub(super) const SPILL_MAX_CELLS: usize = SPILL_MAX_ROWS;
pub(super) const SPILL_MAX_BYTES: usize = 64 * 1024 * 1024;
pub(super) const SPILL_MAX_RECOMPUTE_CELLS: usize = 2_000_000;

pub(super) struct EvalMatrix {
    pub(super) rows: usize,
    pub(super) columns: usize,
    cells: Cells<'static>,
    accounted_bytes: u64,
}

impl EvalMatrix {
    /// An array from its `values`, row by row.
    pub(super) fn new(rows: usize, columns: usize, values: Vec<Value>) -> Self {
        Self::from(Cells::from_rows(Extent { rows, columns }, values))
    }

    pub(super) const fn cells(&self) -> &Cells<'static> {
        &self.cells
    }

    pub(super) const fn cell_count(&self) -> usize {
        self.rows.saturating_mul(self.columns)
    }

    /// The value at `row` and `column`, which must lie in the array.
    pub(super) fn value(&self, row: usize, column: usize) -> Value {
        self.cells.value(row, column)
    }

    /// The value at `index`, counted row by row.
    pub(super) fn value_at(&self, index: usize) -> Value {
        self.value(index.div_euclid(self.columns), index % self.columns)
    }

    /// The values of `row`, or none when the array has fewer rows.
    pub(super) fn row(&self, row: usize) -> Vec<Value> {
        if row >= self.rows {
            return Vec::new();
        }

        (0..self.columns)
            .map(|column| self.value(row, column))
            .collect()
    }

    /// The error that the whole array is, when it is one cell with an error.
    pub(super) fn lone_error(&self) -> Option<FormulaError> {
        match self.value(0, 0) {
            Value::Error(error) if self.cell_count() == 1 => Some(error),
            Value::Error(_) | Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => {
                None
            }
        }
    }

    /// Every value, row by row. The rows that repeat are given again each time,
    /// so a function that can use [`Cells::runs`] is faster with that.
    pub(super) fn values(&self) -> impl Iterator<Item = Value> + '_ {
        self.cells.values()
    }

    /// [`Cells::try_each`].
    pub(super) fn try_each(
        &self,
        each: impl FnMut(Value) -> FormulaResult<()>,
    ) -> FormulaResult<()> {
        self.cells.try_each(each)
    }
}

impl From<Cells<'static>> for EvalMatrix {
    fn from(cells: Cells<'static>) -> Self {
        let Extent { rows, columns } = cells.size();
        // A path that skipped the shape check still cannot hand an oversized
        // array to a preview: the refusal is sticky, so the preview fails.
        let held_cells = cells.held_cells();
        let _refused = preview_limits::array(held_cells);
        MATRIX_CELLS_BUILT.set(MATRIX_CELLS_BUILT.get().wrapping_add(held_cells));

        let held_bytes = if cells.short_values().is_some() {
            held_cells * size_of::<Value>()
        } else {
            cells.held_bytes()
        };
        let bytes = u64::try_from(held_bytes).unwrap_or(u64::MAX);
        MATRIX_RESOURCE_STATS.with(|stats| {
            let [live, peak, allocations] = stats.get();
            let current = live.saturating_add(bytes);
            stats.set([current, peak.max(current), allocations.saturating_add(1)]);
        });

        Self {
            rows,
            columns,
            cells,
            accounted_bytes: bytes,
        }
    }
}

impl EvalMatrix {
    /// The values of a short array, to be overwritten.
    pub(super) const fn short_values_mut(&mut self) -> Option<&mut [Value]> {
        self.cells.short_values_mut()
    }

    pub(super) fn into_first(self) -> Value {
        self.value(0, 0)
    }

    pub(super) fn into_node(self) -> Ast {
        Ast::Array(Box::new(ArrayLiteral {
            columns: u32_from_usize(self.columns),
            values: self.values().collect(),
        }))
    }
}

impl Drop for EvalMatrix {
    fn drop(&mut self) {
        MATRIX_RESOURCE_STATS.with(|stats| {
            let [current, peak, allocations] = stats.get();
            stats.set([
                current.saturating_sub(self.accounted_bytes),
                peak,
                allocations,
            ]);
        });
    }
}

impl EvalMatrix {
    /// The cell count of an array of `rows` × `columns` that is about to be
    /// built, checked against the array shape, cell and byte limits and,
    /// during a result preview, its smaller array limit.
    pub(super) fn validate_shape(
        rows: usize,
        columns: usize,
        value_buffers: usize,
        extra_bytes: usize,
    ) -> Result<usize, FormulaError> {
        let cells = Self::validate_buffers(rows, columns, value_buffers, extra_bytes)?;
        preview_limits::array(cells)?;
        Ok(cells)
    }

    /// Whether an array may hold `cells` different values. Rows that repeat
    /// count once.
    pub(super) fn validate_held(cells: usize) -> Result<(), FormulaError> {
        if cells.saturating_mul(size_of::<Value>()) > SPILL_MAX_BYTES {
            return Err(FormulaError::Num);
        }
        preview_limits::array(cells)
    }

    /// The cell count of a reference read in place, checked against the
    /// array shape limit. Nothing is allocated, so a preview's smaller array
    /// limit does not apply.
    pub(super) fn validate_reference_shape(
        rows: usize,
        columns: usize,
    ) -> Result<usize, FormulaError> {
        Self::validate_buffers(rows, columns, 1, 0)
    }

    fn validate_buffers(
        rows: usize,
        columns: usize,
        value_buffers: usize,
        extra_bytes: usize,
    ) -> Result<usize, FormulaError> {
        // A row may be wider than a sheet, as TOROW of a whole column: only a
        // spill needs the sheet's width, and gives `#SPILL!` without it.
        if rows == 0 || columns == 0 {
            return Err(FormulaError::Num);
        }
        let cells = rows
            .checked_mul(columns)
            .filter(|cells| *cells <= SPILL_MAX_CELLS)
            .ok_or(FormulaError::Num)?;

        let value_bytes = cells
            .checked_mul(size_of::<Value>())
            .and_then(|bytes| bytes.checked_mul(value_buffers))
            .and_then(|bytes| bytes.checked_add(extra_bytes))
            .ok_or(FormulaError::Num)?;
        if value_bytes > SPILL_MAX_BYTES {
            return Err(FormulaError::Num);
        }
        Ok(cells)
    }

    /// Whether one or two copies of the array stay within the byte limit. A
    /// short array's always do, even with the longest texts.
    pub(super) fn validate_copies(&self, copies: usize) -> Result<(), FormulaError> {
        debug_assert!(copies <= 2, "short arrays aren't measured");
        if self.cells.short_values().is_some() {
            return Ok(());
        }

        if self
            .bytes()
            .checked_mul(copies)
            .is_none_or(|needed| needed > SPILL_MAX_BYTES)
        {
            return Err(FormulaError::Num);
        }
        Ok(())
    }

    /// The memory that the array holds, with its texts.
    pub(super) fn bytes(&self) -> usize {
        self.cells.held_bytes() + self.cells.text_bytes()
    }

    pub(super) fn get(&self, row: usize, column: usize) -> Option<Value> {
        (row < self.rows && column < self.columns).then(|| self.value(row, column))
    }
}

/// Adds the bytes of `value`'s text to `bytes`, the running size of a matrix
/// being built element by element; `#NUM!` once it passes
/// [`SPILL_MAX_BYTES`].
#[inline]
pub(super) fn add_text_bytes(bytes: &mut usize, value: &Value) -> Result<(), FormulaError> {
    let Value::Text(text) = value else {
        return Ok(());
    };
    *bytes = bytes.checked_add(text.len()).ok_or(FormulaError::Num)?;
    if *bytes > SPILL_MAX_BYTES {
        return Err(FormulaError::Num);
    }
    Ok(())
}

pub(super) fn optional_ast(arguments: &[Ast], index: usize) -> Option<&Ast> {
    match arguments.get(index) {
        Some(Ast::Missing) | None => None,
        value => value,
    }
}

/// The range of an argument written as a range, such as `A1:B10` or
/// `Sheet2!$A$1:$A$9`. A single-cell reference, a defined name or a LET value
/// returns `None`: functions that read a lone cell as a scalar value coerce it
/// differently from a range.
pub(super) fn written_range(ast: &Ast, names: NameScope<'_>) -> Option<CellRange> {
    match ast {
        Ast::Range(..) | Ast::AbsRange(..) => range_from_ast(ast, names),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

/// Whether `argument` is written as a range: a range, a table column or a
/// defined name of a range. A lone cell, a LET value or a formula is not.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node is not a written range"
)]
pub(crate) fn is_range_argument(argument: &Ast, names: NameScope<'_>) -> bool {
    match argument {
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Structured(..) => true,
        Ast::DefinedName(used, _) => names.range_family(*used).is_some(),
        _ => false,
    }
}

/// The range an argument of an aggregate or statistic names: a written
/// range, a defined name of one, a table column or an intersection. A lone
/// cell is a value there, not a range.
pub(super) fn argument_range(argument: &Ast, names: NameScope<'_>) -> Option<CellRange> {
    match argument {
        Ast::Range(..) | Ast::AbsRange(..) => range_from_ast(argument, names),
        Ast::DefinedName(used, _) => names.range_family(*used),
        Ast::Structured(reference) => reference.cells().ok(),
        Ast::Func(Func::Intersect, operands, _) => intersection_range(operands, names).ok(),
        Ast::Func(Func::RangeOp, operands, _) => written_range_operator(operands, names),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Cell(..)
        | Ast::Detached(_)
        | Ast::AbsCell(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

/// The cells the defined name `used` covers: its range, or its formula's when
/// that is one reference. Out of line, as [`NameScope::range_family`] is.
#[inline(never)]
fn name_reference_family(used: NameUse, names: NameScope<'_>) -> Option<CellRange> {
    let read = names.read(used);
    read.range().or_else(|| {
        read.with_formula(|expression| range_from_ast(expression, names))
            .flatten()
    })
}

/// The cells a reference argument covers, reading defined names through
/// `names`; `None` when `ast` is not one reference. A written range, the
/// argument most callers meet, is read inline; every other node takes
/// [`node_range`].
#[inline]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node takes the full walk; listing them here would only repeat it"
)]
pub(crate) fn range_from_ast(ast: &Ast, names: NameScope<'_>) -> Option<CellRange> {
    match ast {
        Ast::Range(r0, c0, r1, c1, flags) => {
            Some(placed_range(names.sheet, (*r0, *c0), (*r1, *c1), *flags))
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            Some(placed_range(sheet.handle, (*r0, *c0), (*r1, *c1), *flags))
        }
        _ => node_range(ast, names),
    }
}

/// [`range_from_ast`] of any node; out of line, so its callers stay small.
#[inline(never)]
fn node_range(ast: &Ast, names: NameScope<'_>) -> Option<CellRange> {
    let formula_sheet = names.sheet;
    match ast {
        Ast::LetSlot { expression, .. } => range_from_ast(expression, names),
        Ast::DefinedName(used, _) => name_reference_family(*used, names),
        Ast::Cell(row, column, flags) => {
            let (placed_row, placed_col) = placed_cell(*row, *column, *flags);
            Some(CellRange::new(
                formula_sheet,
                placed_row,
                placed_col,
                placed_row,
                placed_col,
            ))
        }
        Ast::AbsCell(sheet, row, column, flags) => {
            let (placed_row, placed_col) = placed_cell(*row, *column, *flags);
            Some(CellRange::new(
                sheet.handle,
                placed_row,
                placed_col,
                placed_row,
                placed_col,
            ))
        }
        Ast::Range(r0, c0, r1, c1, flags) => {
            Some(placed_range(formula_sheet, (*r0, *c0), (*r1, *c1), *flags))
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            Some(placed_range(sheet.handle, (*r0, *c0), (*r1, *c1), *flags))
        }
        Ast::Structured(reference) => reference.cells().ok(),
        Ast::Func(Func::Intersect, operands, _) => intersection_range(operands, names).ok(),
        Ast::Func(Func::RangeOp, operands, _) => written_range_operator(operands, names),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Detached(_)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..)
        | Ast::LetName { .. }
        | Ast::Array { .. }
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_) => None,
    }
}

/// The range the range operator covers when every operand is a written or
/// named reference on one sheet, as in `A1:A2:A5`; `None` when an operand
/// is known only at run time, which evaluation resolves
/// (`CellStore::range_operator_range`), or the operands lie on different
/// sheets, which it reports.
fn written_range_operator(operands: &[Ast], names: NameScope<'_>) -> Option<CellRange> {
    let mut covered: Option<CellRange> = None;
    for operand in operands {
        let range = range_from_ast(operand, names)?;
        covered = Some(match covered {
            Some(so_far) if so_far.sheet != range.sheet => return None,
            Some(so_far) => super::range_union(so_far, range),
            None => range,
        });
    }
    covered
}

/// The cells every operand of an intersection covers. Every operand must be
/// a single-area reference: anything else is `#VALUE!` (`#REF!` for a deleted
/// reference). References that share no cell, or sit on different sheets,
/// are `#NULL!`.
pub(crate) fn intersection_range(
    operands: &[Ast],
    names: NameScope<'_>,
) -> Result<CellRange, FormulaError> {
    let mut common: Option<CellRange> = None;
    let mut empty = false;

    // Every operand is checked before an empty result is reported, so a
    // non-reference operand stays #VALUE! wherever it sits.
    for operand in operands {
        let Some(range) = range_from_ast(operand, names) else {
            return Err(match operand {
                Ast::InvalidRef | Ast::Detached(_) => FormulaError::Ref,
                Ast::Num(_)
                | Ast::Str(_)
                | Ast::Bool(_)
                | Ast::Error(_)
                | Ast::Missing
                | Ast::Name(_)
                | Ast::DefinedName(..)
                | Ast::UnresolvedStructured(_)
                | Ast::Structured(_)
                | Ast::Cell(..)
                | Ast::AbsCell(..)
                | Ast::Range(..)
                | Ast::AbsRange(..)
                | Ast::SheetSpan(_)
                | Ast::Func(..)
                | Ast::UnknownFunc(..)
                | Ast::Bin(..)
                | Ast::Cmp(..)
                | Ast::Neg(..)
                | Ast::Pos(..)
                | Ast::Percent(..)
                | Ast::Chain(..)
                | Ast::LetSlot { .. }
                | Ast::LetName { .. }
                | Ast::Array { .. } => FormulaError::Value,
                Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
                    FormulaError::Value
                }
            });
        };
        let Some(current) = common else {
            common = Some(range);
            continue;
        };
        let overlap = CellRange::new(
            range.sheet,
            current.row_start.max(range.row_start),
            current.col_start.max(range.col_start),
            current.row_end.min(range.row_end),
            current.col_end.min(range.col_end),
        );
        if current.sheet != range.sheet
            || overlap.row_start > overlap.row_end
            || overlap.col_start > overlap.col_end
        {
            empty = true;
        } else {
            common = Some(overlap);
        }
    }

    match common {
        Some(_) if empty => Err(FormulaError::Null),
        Some(range) => Ok(range),
        None => Err(FormulaError::Value),
    }
}

impl CellStore {
    /// The values that an expression such as `INDIRECT(A1)` gives in the cell, row
    /// by row. The error can be that something isn't loaded.
    pub(crate) fn values_named_by(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        cell: CellKey,
    ) -> Result<Vec<Value>, FormulaError> {
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();
        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };
        let _origin = super::place::FormulaOriginGuard::push(cell);
        let calculation = super::not_loaded::Calculation::start();
        let resolved = self.resolve_spill_refs(ast, sheet, &mut pass, 0);
        let matrix = self.eval_matrix_arg(&resolved, sheet, &mut pass, 0);

        if calculation.waits() {
            return Err(FormulaError::Loading);
        }
        matrix.map(|found| found.values().collect())
    }

    pub(super) fn eval_matrix_arg(
        &self,
        ast: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        // A table reference is a range, or the error of the rows its table lacks.
        if let Ast::Structured(reference) = ast {
            return self.eval_range_matrix(reference.cells()?, pass, depth);
        }
        let Some(range) = range_from_ast(ast, self.name_scope(formula_sheet)) else {
            let Some(result) = self.eval_dynamic_array(ast, formula_sheet, pass, depth + 1) else {
                return Err(FormulaError::Value);
            };
            let matrix = result?;
            matrix.validate_copies(2)?;
            return Ok(matrix);
        };
        self.eval_range_matrix(range, pass, depth)
    }

    /// The array that a range gives, with empty rows and columns where its sheet
    /// stores no cell; see [`Self::array_size`].
    pub(super) fn eval_range_matrix(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        let view = range_view::RangeView::clipped(self, range, depth)?;
        let (rows, columns) = view.shape();
        let size = self.written_size(range, Extent { rows, columns });
        view.materialize(size, pass)
    }

    /// [`Self::eval_matrix_arg`] for a reader that skips empty cells at the end
    /// of a range.
    pub(super) fn stored_matrix_arg(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        match range_from_ast(ast, self.name_scope(sheet)) {
            Some(range) => self.stored_range_matrix(range, pass, depth),
            None => self.eval_matrix_arg(ast, sheet, pass, depth),
        }
    }

    /// The part of a range that its sheet stores.
    pub(super) fn stored_range_matrix(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        let view = range_view::RangeView::new(self, range, depth)?;
        let (rows, columns) = view.shape();
        view.materialize(Extent { rows, columns }, pass)
    }
}

#[cfg(test)]
mod tests {
    use super::{matrix_resource_stats, reset_matrix_resource_stats, EvalMatrix};
    use crate::types::Value;

    #[test]
    fn matrix_resource_stats_track_concurrent_peak_and_release() {
        reset_matrix_resource_stats();
        let first_bytes = {
            let _first = EvalMatrix::new(1, 2, vec![Value::Number(1.0), Value::Number(2.0)]);
            let first_bytes = matrix_resource_stats()[0];
            assert!(first_bytes > 0);
            {
                let _second = EvalMatrix::new(1, 1, vec![Value::Blank]);
                let [current, peak, allocations] = matrix_resource_stats();
                assert_eq!(current, peak);
                assert!(current > first_bytes);
                assert_eq!(allocations, 2);
            }
            assert_eq!(matrix_resource_stats()[0], first_bytes);
            first_bytes
        };
        let [current, peak, allocations] = matrix_resource_stats();
        assert_eq!(current, 0);
        assert!(peak > first_bytes);
        assert_eq!(allocations, 2);
    }
}
