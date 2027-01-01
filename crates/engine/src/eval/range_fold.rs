//! Typed range folds: reductions read a range's kind and payload arrays in
//! place instead of building a value per cell.

use std::ops::Range;

use super::areas::has_areas;
use super::argument::{may_pass_reference, ArgumentList, ArgumentSlot, ValueSource};
use super::cells::{Cells, ColumnRows, Rows, Run};
use super::clipped_range::ClippedRange;
use super::functions::{treats_cell_as_reference, ReductionFold};
use super::matrix::EvalMatrix;
use super::preview_limits::{self, RangeRead};
use super::range_reader::RangeReader;
use super::shape::Extent;
use super::value::aggregate_number;
use super::{literal_cell_value, produces_array_with, EvalAt, EvalPass, Shapes};

use crate::calc::{Ast, Func, Shape};
use crate::cells::{payload_num, CellStorage, RawCells};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT, KIND_BOOL,
    KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING, MAX_FUNCTION_ARGS,
};

impl CellStore {
    /// Folds one argument that isn't written as a range: a reference or a value
    /// that a call passes on, or an array. `None` when it's neither.
    #[inline(never)]
    pub(super) fn fold_argument_family(
        &self,
        slot: ArgumentSlot<'_>,
        mixed: &mut MixedFold,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<FormulaResult<()>> {
        if let Some(pushed) = self.push_passed_argument(slot, at, pass, mixed) {
            return Some(pushed.map(|_| ()));
        }

        let found = self.eval_rows(slot.argument, at.sheet, pass, at.depth)?;
        let mut push = |matrix: &EvalMatrix| {
            matrix.validate_copies(2)?;
            if matrix.source() == ValueSource::Typed {
                mixed.push_matrix(matrix).map(|_| ())
            } else if mixed.fold.counts_every_value() {
                let zero = Value::Number(0.0);
                mixed.fold.push_repeated(&zero, matrix.cell_count())
            } else {
                mixed.fold.push_cells(matrix.cells())
            }
        };
        Some(match found {
            Ok(rows) => match rows.whole_matrix() {
                Some(matrix) => push(matrix),
                None => push(&rows.into_matrix()),
            },

            // An array that fails as a whole is one error, given directly.
            // `#NUM!` can also be a size that the engine refuses, which the
            // counting functions must not count.
            Err(error)
                if mixed.fold.counts_errors()
                    && !matches!(
                        error,
                        FormulaError::Loading | FormulaError::Circular | FormulaError::Num
                    ) =>
            {
                mixed.fold.push(&Value::Error(error))
            }
            Err(error) => Err(error),
        })
    }

    pub(super) fn fold_range_argument(
        &self,
        range: CellRange,
        mixed: &mut MixedFold,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<()> {
        self.fold_range(range, &mut mixed.fold, pass, at.depth)
            .map(|_| ())
    }

    /// `SUM` arguments that the streamed reduction does not take: one range,
    /// whose sum a pass shares between formulas, and ranges mixed with scalar
    /// arguments. `None` keeps the other paths.
    ///
    /// The mixed path folds the arguments in order into one running sum, so
    /// the additions happen in the same order as the accumulator's. Errors
    /// follow the accumulator too: an error in a range or in a scalar returns
    /// at once; text that is not a number fails only after every argument is
    /// read.
    #[inline(never)]
    pub(super) fn eval_sum_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<EvalResult> {
        if let [argument] = arguments {
            let names = self.name_scope(sheet);
            let range = super::matrix::range_from_ast(argument, names)?;

            // A direct range argument stops at the recursion limit before it
            // reads a cell; other one-range forms check depth per cell.
            let direct = super::matrix::is_range_argument(argument, names);
            if direct && depth > FORMULA_RECURSION_LIMIT {
                return Some(Value::Error(FormulaError::Num));
            }
            return Some(self.eval_shared_range_sum(range, pass, depth));
        }

        self.eval_mixed_sum(arguments, sheet, pass, depth)
    }

    /// The mixed-argument half of [`Self::eval_sum_family`], kept out of line
    /// so the shared one-range read stays small.
    #[inline(never)]
    fn eval_mixed_sum(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<EvalResult> {
        let names = self.name_scope(sheet);
        if arguments.is_empty()
            || arguments.len() > MAX_FUNCTION_ARGS
            || arguments
                .iter()
                .all(|argument| super::matrix::range_from_ast(argument, names).is_some())
            || !arguments.iter().all(|argument| {
                sum_scalar_or_range(argument, names, || pass.shapes(names)).is_some()
            })
        {
            return None;
        }

        let mut sum = MixedFold::new(Func::Sum)?;
        for argument in arguments {
            // The walk above let only a call pass that is no array, and this one stays none.
            if matches!(argument, Ast::Func(.., shape) if shape.get() == Shape::Scalar) {
                if let Err(error) =
                    self.sum_argument(argument, &mut sum, EvalAt::new(sheet, depth), pass)
                {
                    return Some(Value::Error(error));
                }
                continue;
            }

            let result = match sum_scalar_or_range(argument, names, || pass.shapes(names))? {
                SumArg::Range(range) => self
                    .fold_range(range, &mut sum.fold, pass, depth)
                    .map(|_| ()),
                SumArg::Scalar { reference: true } => sum.push(
                    &self.eval_ast(argument, sheet, pass, depth),
                    ValueSource::Cell,
                ),
                SumArg::Scalar { reference: false } => {
                    self.sum_argument(argument, &mut sum, EvalAt::new(sheet, depth), pass)
                }
            };
            if let Err(error) = result {
                return Some(Value::Error(error));
            }
        }

        Some(sum.finish())
    }

    /// Adds one argument that isn't written as a reference. One that a call
    /// passes on is read as a range.
    #[inline(never)]
    fn sum_argument(
        &self,
        argument: &Ast,
        sum: &mut MixedFold,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let slot = ArgumentSlot {
            func: Func::Sum,
            index: 0,
            argument,
        };
        // SUM reads every argument as a reference, so the tables needn't be asked.
        let passed = may_pass_reference(argument)
            .then(|| self.push_returned(slot, at, pass, sum))
            .flatten();
        match passed {
            Some(pushed) => pushed.map(|_| ()),
            None => sum.push(
                &self.eval_ast(argument, at.sheet, pass, at.depth),
                ValueSource::Typed,
            ),
        }
    }

    /// One range's `SUM`. Formulas over the same literal-only range in a pass
    /// read one scan; a range with one reader keeps no shared sum.
    #[inline]
    fn eval_shared_range_sum(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let kept = pass.results.kept(range);
        if let Some(sum) = kept.and_then(|stores| stores.last_sum(range)) {
            return sum_value(sum);
        }

        self.scan_range_sum(range, pass, depth)
    }

    /// Scans one range for [`Self::eval_shared_range_sum`] and shares the sum
    /// when the range holds only literals and more than one formula reads it.
    #[inline(never)]
    fn scan_range_sum(
        &self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let shared_group = self
            .graph
            .index()
            .and_then(|index| index.shared_range_group(range));
        if let Some((group, _)) = shared_group {
            let kept = pass.results.kept(range);
            if let Some(sum) = kept.and_then(|stores| stores.sum(range, group)) {
                return sum_value(sum);
            }
        }

        let Some(mut fold) = ReductionFold::new(Func::Sum) else {
            return Value::Error(FormulaError::Value);
        };
        let folded = self
            .fold_range(range, &mut fold, pass, depth)
            .and_then(|literal_only| match fold.finish() {
                Value::Number(sum) => Ok((sum, literal_only)),
                Value::Error(error) => Err(error),
                Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
            });
        let (sum, literal_only) = match folded {
            Ok((sum, literal_only)) => (Ok(sum), literal_only),
            Err(error) => (Err(error), false),
        };
        if let (Some(group), true, Some(kept)) =
            (shared_group, literal_only, pass.results.kept(range))
        {
            kept.share_sum(range, group, sum);
        }
        sum_value(sum)
    }

    /// Folds `range` into `fold` in row-major order, with the checks and
    /// errors of [`RangeReader`]. Nothing is copied, so no cell limit applies.
    ///
    /// Dense sources are read from their kind and payload arrays: a literal or
    /// empty cell needs no value, and only other cells are evaluated. Returns
    /// whether every cell was a literal or empty source.
    ///
    /// Out of line: it is large, and runs once for each range.
    #[inline(never)]
    pub(super) fn fold_range(
        &self,
        range: CellRange,
        fold: &mut ReductionFold,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<bool, FormulaError> {
        let ClippedRange {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge,
        } = ClippedRange::of(self, range)?;
        if is_past_edge {
            // No reduction reads an empty cell.
            return Ok(true);
        }

        let data = &self.sheets[range.sheet];
        let dense = data.cells.dense_sources();
        let (Some(sources), true) = (dense, depth < FORMULA_RECURSION_LIMIT) else {
            return self.fold_by_cell(range, fold, pass, depth);
        };

        let first_cell = (row_start, col_start);
        preview_limits::range(data, first_cell, (rows, columns), RangeRead::Typed)?;
        let RawCells { kinds, payloads } = sources.raw();

        // A single column is one contiguous run of storage: fold it as a
        // slice when it holds only numbers and empty cells. One cell is
        // cheaper by itself.
        if columns == 1 && rows > 1 {
            let start = data.cells.index(row_start, col_start);
            let column = kinds
                .get(start..start + rows)
                .zip(payloads.get(start..start + rows));
            if let Some(result) =
                column.and_then(|(kinds, payloads)| fold.push_number_column(kinds, payloads))
            {
                return result.map(|()| true);
            }
        }

        // Whether the cell was a literal or empty source.
        let mut fold_cell = |row: usize, column: usize| -> Result<bool, FormulaError> {
            let index = data.cells.index(row, column);
            match kinds[index] {
                KIND_EMPTY => {}
                KIND_NUMBER => {
                    let number = payload_num(payloads[index]);
                    let finite = Some(number).filter(|value| value.is_finite());
                    fold.push_number(finite.ok_or(FormulaError::Num)?);
                }
                kind @ (KIND_STRING | KIND_BOOL | KIND_ERROR) => {
                    push_cell(
                        fold,
                        &literal_cell_value(&self.strings, kind, payloads[index]),
                    )?;
                }
                _ => {
                    let value = self.dense_value_at(range.sheet, depth, (row, column), pass);
                    push_cell(fold, &value)?;
                    return Ok(false);
                }
            }
            Ok(true)
        };
        let mut literal_only = true;
        for row in row_start..row_start + rows {
            for column in col_start..col_start + columns {
                literal_only &= fold_cell(row, column)?;
            }
        }
        Ok(literal_only)
    }

    /// [`Self::fold_range`] for a sheet with a data source, and at the depth
    /// limit, where every cell fails.
    #[inline(never)]
    fn fold_by_cell(
        &self,
        range: CellRange,
        fold: &mut ReductionFold,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<bool, FormulaError> {
        let mut reader = RangeReader::new(self, range, depth)?;

        let cells = &self.sheets[range.sheet].cells;
        let (rows, columns) = reader.shape();
        if columns == 1 && cells.is_paged() && depth < FORMULA_RECURSION_LIMIT {
            let start = cells.index(
                usize_from_u32(range.row_start),
                usize_from_u32(range.col_start),
            );
            if let Some(result) = fold_paged_number_column(cells, start..start + rows, fold) {
                return result.map(|()| true);
            }
        }

        while let Some(value) = if fold.counts_errors() {
            reader.next_allow_errors(pass)?
        } else {
            reader.next(pass)?
        } {
            fold.push(&value)?;
        }
        Ok(false)
    }
}

impl ReductionFold {
    /// Folds the cells of an array row by row. Empty rows cost nothing.
    pub(super) fn push_cells(&mut self, cells: &Cells) -> FormulaResult<()> {
        if let Some(values) = cells.short_values() {
            return values.iter().try_for_each(|value| self.push(value));
        }

        let columns = cells.size().columns;
        for run in cells.runs() {
            match run.rows {
                Rows::Empty => {}
                Rows::Same([value]) if columns == 1 => self.push_repeated(value, run.count)?,
                Rows::Each(held) if columns == 1 => {
                    self.push_column(held.column(0), run.count)?;
                }
                Rows::Each(_) | Rows::Same(_) | Rows::Counting(_) => {
                    self.push_rows(run, columns)?;
                }
            }
        }
        Ok(())
    }

    /// Folds the rows of `run`, `columns` in each. `1:100` has 16,384 columns, of
    /// which only the filled ones differ; the last of them stands for the rest.
    fn push_rows(&mut self, run: Run<'_>, columns: usize) -> FormulaResult<()> {
        let differing = run.rows.distinct_columns().min(columns);
        let last = differing - 1;
        let shown: Vec<_> = (0..differing).map(|index| run.rows.column(index)).collect();
        for row in 0..run.count {
            for column in &shown[..last] {
                self.push(&column.value(row))?;
            }
            self.push_repeated(&shown[last].value(row), columns - last)?;
        }
        Ok(())
    }

    fn push_column(&mut self, rows: ColumnRows<'_>, count: usize) -> FormulaResult<()> {
        let values = match rows {
            ColumnRows::Same(value) => return self.push_repeated(value, count),
            ColumnRows::Each(values) => values,
        };
        let RawCells { kinds, payloads } = values.raw();
        if let Some(folded) = self.push_number_column(kinds, payloads) {
            return folded;
        }

        (0..count).try_for_each(|row| self.push(&values.value(row)))
    }
}

/// Pushes `value` into `fold`. An error stops the fold unless it counts
/// errors.
#[inline]
fn push_cell(fold: &mut ReductionFold, value: &Value) -> Result<(), FormulaError> {
    if let (Value::Error(error), false) = (value, fold.counts_errors()) {
        return Err(*error);
    }
    fold.push(value)
}

/// A fold of ranges, arrays and values while its arguments are read.
pub(super) struct MixedFold {
    fold: ReductionFold,
    /// The first error from reading a value as a number, which counts only
    /// once every argument is read.
    deferred: Option<FormulaError>,
}

impl ArgumentList for MixedFold {
    fn push_value(&mut self, value: Value, source: ValueSource) -> Result<(), FormulaError> {
        self.push(&value, source)
    }

    fn push_area(
        &mut self,
        area: CellRange,
        depth: usize,
        store: &CellStore,
        pass: &mut EvalPass<'_>,
    ) -> Result<Extent, FormulaError> {
        // A fold keeps no shapes.
        store
            .fold_range(area, &mut self.fold, pass, depth)
            .map(|_| Extent::CELL)
    }
}

impl MixedFold {
    /// `None` when the function needs its values.
    pub(super) fn new(func: Func) -> Option<Self> {
        ReductionFold::new(func).map(|fold| Self {
            fold,
            deferred: None,
        })
    }

    pub(super) fn finish(self) -> EvalResult {
        match self.deferred {
            Some(error) => Value::Error(error),
            None => self.fold.finish(),
        }
    }

    fn push(&mut self, value: &Value, source: ValueSource) -> Result<(), FormulaError> {
        if matches!(value, Value::Error(_)) {
            return push_cell(&mut self.fold, value);
        }
        if self.fold.counts_every_value() {
            let is_empty_cell = source == ValueSource::Cell && matches!(value, Value::Blank);
            if !is_empty_cell {
                self.fold.push_number(0.0);
            }
            return Ok(());
        }

        match aggregate_number(value, source != ValueSource::Typed) {
            Ok(Some(number)) => self.fold.push_number(number),
            Ok(None) => {}
            Err(_) if self.fold.counts_errors() => {}
            Err(error) => {
                self.deferred.get_or_insert(error);
            }
        }
        Ok(())
    }
}

/// Folds one paged column of numbers and empty cells from its clean pages, as
/// the dense column fold does. `None`, having folded nothing, when a run has
/// an edit or calculated overlay, an unloaded cell or a cell of another kind:
/// the caller then reads it cell by cell. The first pass checks every run, so
/// a column is folded whole or not at all.
#[inline(never)]
fn fold_paged_number_column(
    cells: &CellStorage,
    column: Range<usize>,
    fold: &mut ReductionFold,
) -> Option<Result<(), FormulaError>> {
    let mut start = column.start;
    while start < column.end {
        let run = cells.run(start, column.end);
        let kinds = run.clean_sources()?.kinds;
        if kinds
            .iter()
            .any(|&kind| kind != KIND_EMPTY && kind != KIND_NUMBER)
        {
            return None;
        }
        start = run.end;
    }

    let mut start = column.start;
    while start < column.end {
        let run = cells.run(start, column.end);
        let folded = match run.clean_sources()? {
            RawCells { kinds: [], .. } => Some(Ok(())),
            RawCells { kinds, payloads } => fold.push_number_column(kinds, payloads),
        };
        match folded {
            Some(Ok(())) => {}
            Some(Err(error)) => return Some(Err(error)),
            // The first pass checked every kind, so no run is refused here.
            None => return Some(Err(FormulaError::Num)),
        }
        start = run.end;
    }
    Some(Ok(()))
}

/// How the accumulator reads one `SUM` argument.
#[expect(
    variant_size_differences,
    reason = "a stack value per `SUM` argument; boxing the range would allocate per argument on the common path"
)]
enum SumArg {
    Range(CellRange),
    /// A value; `reference` marks a one-cell reference, whose text and
    /// logical values are skipped as a range's are.
    Scalar {
        reference: bool,
    },
}

/// The accumulator's reading of `arg`, its defined names read through
/// `names`, or `None` for arguments the mixed path leaves to it: arrays,
/// unions and names that hold one, sheet spans, intersections and missing
/// arguments. `shapes` is built only for a node whose shape is decided when
/// asked ([`produces_array_with`]).
fn sum_scalar_or_range<'s>(
    argument: &Ast,
    names: NameScope<'_>,
    shapes: impl Fn() -> Shapes<'s>,
) -> Option<SumArg> {
    match argument {
        Ast::Range(..) | Ast::AbsRange(..) | Ast::Structured(_) => {
            super::matrix::range_from_ast(argument, names).map(SumArg::Range)
        }
        Ast::DefinedName(used, _) => match names.range_family(*used) {
            Some(range) => Some(SumArg::Range(range)),
            None if produces_array_with(argument, &shapes) || has_areas(argument, names) => None,
            None => Some(SumArg::Scalar { reference: false }),
        },
        Ast::Cell(..) | Ast::AbsCell(..) => Some(SumArg::Scalar {
            reference: treats_cell_as_reference(Func::Sum),
        }),
        Ast::Missing | Ast::Func(Func::Union | Func::Intersect, ..) | Ast::SheetSpan(_) => None,
        _ if produces_array_with(argument, &shapes) => None,
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Name(_)
        | Ast::UnresolvedStructured(_)
        | Ast::Detached(_)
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
        | Ast::Array { .. } => Some(SumArg::Scalar { reference: false }),
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => {
            Some(SumArg::Scalar { reference: false })
        }
    }
}

const fn sum_value(sum: Result<f64, FormulaError>) -> EvalResult {
    match sum {
        Ok(total) => Value::Number(total),
        Err(error) => Value::Error(error),
    }
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;

    /// A: 0.1, "7", TRUE, blank, 0.2, =A1*3, =1/0 in rows 1-7. B1:B3 hold
    /// 1e16, 1, 1. Each case lists the expected display text.
    fn store() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 10);
        store.set_number(sheet, 0, 0, 0.1, 0);
        store.set_string(sheet, 1, 0, "7", 0);
        store.set_bool(sheet, 2, 0, true, 0);
        store.set_number(sheet, 4, 0, 0.2, 0);
        store.set_formula(sheet, 5, 0, "=A1*3", 0);
        store.set_formula(sheet, 6, 0, "=1/0", 0);
        store.set_number(sheet, 0, 1, 1e16, 0);
        store.set_number(sheet, 1, 1, 1.0, 0);
        store.set_number(sheet, 2, 1, 1.0, 0);
        (store, sheet)
    }

    fn sum(source: &str) -> (f64, Option<String>) {
        let (mut store, sheet) = store();
        store.set_formula(sheet, 0, 3, source, 0);
        store.recompute(sheet);
        let cell = store.get_cell(sheet, 0, 3);
        (cell.num(), cell.string())
    }

    #[test]
    fn mixed_sum_errors_keep_their_order() {
        // A range error returns at once, before a later scalar error.
        assert_eq!(sum("=SUM(A1:A7,\"x\")").1.as_deref(), Some("#DIV/0!"));
        // Non-numeric direct text fails only after every argument is read,
        // so a later range error wins.
        assert_eq!(sum("=SUM(\"x\",A7:A7,1)").1.as_deref(), Some("#DIV/0!"));
        assert_eq!(sum("=SUM(\"x\",A1:A2,1)").1.as_deref(), Some("#VALUE!"));
        // A scalar error returns at once.
        assert_eq!(sum("=SUM(1/0,A1:A2)").1.as_deref(), Some("#DIV/0!"));
        assert_eq!(sum("=SUM(A1:A2,9E307,9E307)").1.as_deref(), Some("#NUM!"));
    }

    /// A column with a cell of another kind is read cell by cell, and a
    /// non-finite number fails every reduction, wherever it sits in the
    /// column, as it does cell by cell.
    #[test]
    fn number_columns_with_other_kinds_or_infinity_match_the_cell_path() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 50);
        for row in 0..50 {
            store.set_number(sheet, row, 0, row as f64, 0);
            store.set_number(sheet, row, 1, row as f64, 0);
        }
        store.set_string(sheet, 10, 0, "text", 0);
        store.set_number(sheet, 40, 1, f64::NEG_INFINITY, 0);
        let sources = [
            "=SUM(A1:A50)",
            "=COUNT(A1:A50)",
            "=COUNTA(A1:A50)",
            "=MIN(A1:A50)",
            "=SUM(B1:B50)",
            "=AVERAGE(B1:B50)",
            "=MAX(B1:B50)",
            "=COUNT(B1:B50)",
        ];
        for (row, source) in sources.iter().enumerate() {
            store.set_formula(sheet, row, 3, source, 0);
        }
        store.recompute(sheet);

        let number = |row| store.get_cell(sheet, row, 3).num();
        assert_eq!(number(0), f64::from((0..50).sum::<i32>()) - 10.0);
        assert_eq!(number(1), 49.0);
        assert_eq!(number(2), 50.0);
        assert_eq!(number(3), 0.0);
        for (row, source) in sources.iter().enumerate().skip(4) {
            let error = store.get_cell(sheet, row, 3).string();
            assert_eq!(error.as_deref(), Some("#NUM!"), "{source}");
        }
    }
}
