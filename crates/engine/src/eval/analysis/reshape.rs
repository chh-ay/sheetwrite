//! Dynamic array reshaping for the full engine: TOCOL, TOROW, WRAPROWS,
//! WRAPCOLS, EXPAND, HSTACK, VSTACK, and SORTBY.
//!
//! `shape` and `bound` read only argument shapes and literal numbers. The
//! engine calls them before it recalculates cells, so cell values can be out of
//! date there. When every size argument is a literal, they give the exact size
//! of the result. Otherwise `shape` gives a size that the limits accept and
//! `bound` gives an upper bound of cells.

use std::cmp::Ordering;

use super::super::array::{ast_produces_array, Shapes};
use super::super::calc_reason::CalcReason;
use super::super::lift::ValueArgs;
use super::super::matrix::{
    optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_BYTES, SPILL_MAX_CELLS, SPILL_MAX_COLS,
    SPILL_MAX_RECOMPUTE_CELLS, SPILL_MAX_ROWS, UNKNOWN_SIZE_PRECHARGE,
};
use super::super::shape::{ArrayShape, Extent};
use super::super::value::{bool_from_value, compare_values, number_from_value};
use super::super::{EvalAt, EvalPass};
use crate::calc::{Ast, Func, SheetRef, SheetSpanRef};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value, MAX_FUNCTION_ARGS};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    EXPAND,
    HSTACK,
    SORTBY,
    TOCOL,
    TOROW,
    VSTACK,
    WRAPCOLS,
    WRAPROWS,
}

/// The arguments of `function` that take one value: a size, a mode, the
/// padding of WRAPROWS and WRAPCOLS, and each sort order of SORTBY. An array
/// there runs the call once for each element, which keeps the top-left value
/// of its own result (verified in Excel 16.0.20625). EXPAND's padding is not
/// one of them.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::EXPAND
        | Function::TOCOL
        | Function::TOROW
        | Function::WRAPCOLS
        | Function::WRAPROWS => ValueArgs::at(&[1, 2]),
        Function::SORTBY => ValueArgs::every_second_from(2),
        Function::HSTACK | Function::VSTACK => ValueArgs::NONE,
    }
}

/// Largest TOCOL and TOROW `ignore` code: 1 skips blanks, 2 skips errors, 3 skips both.
const MAX_IGNORE_CODE: f64 = 3.0;
const IGNORE_BLANKS: u8 = 1;
const IGNORE_ERRORS: u8 = 2;

/// An EXPAND size above every spill limit. `validate_shape` rejects it.
const OVERSIZED: usize = SPILL_MAX_ROWS + 1;

fn check_arity(function: Function, arguments: &[Ast]) -> Result<(), FormulaError> {
    let is_valid = match function {
        Function::HSTACK | Function::VSTACK => !arguments.is_empty(),
        Function::TOCOL | Function::TOROW => (1..=3).contains(&arguments.len()),
        Function::WRAPCOLS | Function::WRAPROWS => (2..=3).contains(&arguments.len()),
        Function::EXPAND => (2..=4).contains(&arguments.len()),
        // SORTBY(array, by_array1, [order1], by_array2, [order2], ...)
        Function::SORTBY => (2..=MAX_FUNCTION_ARGS).contains(&arguments.len()),
    };
    if is_valid {
        Ok(())
    } else {
        Err(FormulaError::Value)
    }
}

/// The range of 3-D reference `span` on `sheet`, as a reference to that
/// sheet. HSTACK and VSTACK stack a 3-D reference's range from each of its
/// sheets in tab order (verified in Excel 16.0.20625).
const fn span_sheet_range(span: &SheetSpanRef, sheet: SheetHandle) -> Ast {
    Ast::AbsRange(
        SheetRef { handle: sheet },
        span.row_start,
        span.col_start,
        span.row_end,
        span.col_end,
        span.flags,
    )
}

/// The 3-D reference `ast` is, when `function` stacks one.
fn stacked_span(function: Function, ast: &Ast) -> Option<&SheetSpanRef> {
    let Ast::SheetSpan(span) = ast else {
        return None;
    };
    matches!(function, Function::HSTACK | Function::VSTACK).then_some(span)
}

fn sources(function: Function, arguments: &[Ast]) -> &[Ast] {
    if matches!(function, Function::HSTACK | Function::VSTACK) {
        arguments
    } else {
        &arguments[..1]
    }
}

fn is_array_argument(ast: &Ast, shapes: Shapes<'_>) -> bool {
    range_from_ast(ast, shapes.names()).is_some() || ast_produces_array(ast, shapes)
}

enum StaticArgument {
    Omitted,
    Literal(f64),
    Computed,
}

fn literal_number(ast: &Ast) -> Option<f64> {
    match ast {
        Ast::Num(value) if value.is_finite() => Some(*value),
        Ast::Bool(value) => Some(if *value { 1.0 } else { 0.0 }),
        Ast::Neg(inner, _) => literal_number(inner).map(|value| -value),
        Ast::Pos(inner, _) => literal_number(inner),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_)
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. } => None,
    }
}

fn static_argument(arguments: &[Ast], index: usize) -> StaticArgument {
    match optional_ast(arguments, index) {
        None => StaticArgument::Omitted,
        Some(ast) => literal_number(ast).map_or(StaticArgument::Computed, StaticArgument::Literal),
    }
}

enum Estimate {
    /// `evaluate` returns this size or a source error.
    Exact { rows: usize, columns: usize },
    /// A size inside the spill limits, and an upper bound of result cells.
    Approximate {
        rows: usize,
        columns: usize,
        max_cells: usize,
    },
    /// A source has no static shape.
    Unknown,
}

/// The reshape function an analysis `id` names, or `None` for an id of
/// another family.
fn reshape_function(id: u16) -> Option<Function> {
    const FAMILY: u16 = super::known_id(NAMES[0]) >> super::FAMILY_SHIFT;

    (id >> super::FAMILY_SHIFT == FAMILY).then(|| Function::of(id))
}

/// Rows and columns of a source argument, or `None` when only evaluation can
/// tell.
fn source_extent(
    store: &CellStore,
    ast: &Ast,
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<Option<Extent>> {
    if !is_array_argument(ast, pass.shapes(store.name_scope(sheet))) {
        return Ok(Some(Extent::CELL));
    }
    if let Ast::Func(Func::Analysis(id), arguments, _) = ast {
        if let Some(function) = reshape_function(*id) {
            return Ok(match estimate(store, function, arguments, sheet, pass)? {
                Estimate::Exact { rows, columns } => Some(Extent { rows, columns }),
                Estimate::Approximate { .. } | Estimate::Unknown => None,
            });
        }
    }
    match store.matrix_shape(ast, sheet, pass) {
        Ok(shape) => Ok(Some(Extent {
            rows: shape.rows,
            columns: shape.columns,
        })),
        Err(error) if range_from_ast(ast, store.name_scope(sheet)).is_some() => Err(error),
        Err(_) => match store.dynamic_array_bound(ast, sheet, pass) {
            Some(Err(error)) => Err(error),
            Some(Ok(_)) | None => Ok(None),
        },
    }
}

fn literal_expand_size(argument: StaticArgument, source: usize) -> Option<usize> {
    match argument {
        StaticArgument::Omitted => Some(source),
        StaticArgument::Literal(value) if value.trunc() >= source as f64 => {
            Some(if value > SPILL_MAX_ROWS as f64 {
                OVERSIZED
            } else {
                value as usize
            })
        }
        StaticArgument::Literal(_) | StaticArgument::Computed => None,
    }
}

/// Columns per row (WRAPROWS) or rows per column (WRAPCOLS), and the count of
/// rows or columns that the wrap makes.
fn wrap_extent(cells: usize, wrap_count: f64) -> (usize, usize) {
    let wrap = if wrap_count >= cells as f64 {
        cells
    } else {
        wrap_count as usize
    };
    (wrap, cells.div_ceil(wrap))
}

fn stack_extent(
    function: Function,
    extents: impl Iterator<Item = FormulaResult<Option<Extent>>>,
) -> FormulaResult<Option<Extent>> {
    let is_horizontal = function == Function::HSTACK;
    let mut joined = 0usize;
    let mut widest = 0usize;
    for extent in extents {
        let Some(Extent { rows, columns }) = extent? else {
            return Ok(None);
        };
        let (along, across) = if is_horizontal {
            (columns, rows)
        } else {
            (rows, columns)
        };
        joined = joined.checked_add(along).ok_or(FormulaError::Num)?;
        widest = widest.max(across);
    }
    Ok(Some(if is_horizontal {
        Extent {
            rows: widest,
            columns: joined,
        }
    } else {
        Extent {
            rows: joined,
            columns: widest,
        }
    }))
}

fn estimate(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<Estimate, FormulaError> {
    check_arity(function, arguments)?;
    if matches!(function, Function::HSTACK | Function::VSTACK) {
        let extents = arguments
            .iter()
            .flat_map(|ast| match stacked_span(function, ast) {
                Some(span) => {
                    let extent = Extent {
                        rows: usize_from_u32(span.row_end - span.row_start) + 1,
                        columns: usize_from_u32(span.col_end - span.col_start) + 1,
                    };
                    std::iter::repeat_n(Ok(Some(extent)), span.sheets.len())
                }
                None => std::iter::repeat_n(source_extent(store, ast, sheet, pass), 1),
            });
        return Ok(match stack_extent(function, extents)? {
            Some(Extent { rows, columns }) => Estimate::Exact { rows, columns },
            None => Estimate::Unknown,
        });
    }
    let Some(Extent {
        rows: source_rows,
        columns: source_cols,
    }) = source_extent(store, &arguments[0], sheet, pass)?
    else {
        return Ok(Estimate::Unknown);
    };
    let cells = source_rows
        .checked_mul(source_cols)
        .ok_or(FormulaError::Num)?;
    Ok(match function {
        Function::TOCOL | Function::TOROW => to_vector_estimate(function, arguments, cells),
        Function::WRAPCOLS | Function::WRAPROWS => {
            let is_vector = source_rows == 1 || source_cols == 1;
            wrap_estimate(function, arguments, is_vector, cells)
        }
        Function::EXPAND => match (
            literal_expand_size(static_argument(arguments, 1), source_rows),
            literal_expand_size(static_argument(arguments, 2), source_cols),
        ) {
            (Some(rows), Some(columns)) => Estimate::Exact { rows, columns },
            // A computed size is known only after evaluation, and so is the error for a
            // literal below the source size.
            _ => Estimate::Unknown,
        },
        Function::SORTBY => Estimate::Exact {
            rows: source_rows,
            columns: source_cols,
        },
        // Unreachable: the stacks return above, sized from their sources.
        Function::HSTACK | Function::VSTACK => return Err(FormulaError::Value),
    })
}

/// The result size of TOCOL or TOROW over `cells` source cells: exact when
/// nothing is skipped and the scan order is known before evaluation.
fn to_vector_estimate(function: Function, arguments: &[Ast], cells: usize) -> Estimate {
    let keeps_all = match static_argument(arguments, 1) {
        StaticArgument::Omitted => true,
        StaticArgument::Literal(ignore) => ignore.trunc() == 0.0,
        StaticArgument::Computed => false,
    };
    let scan_is_static = !matches!(static_argument(arguments, 2), StaticArgument::Computed);
    let is_column = function == Function::TOCOL;
    match (is_column, keeps_all && scan_is_static) {
        (true, true) => Estimate::Exact {
            rows: cells,
            columns: 1,
        },
        (true, false) => Estimate::Approximate {
            rows: cells,
            columns: 1,
            max_cells: cells,
        },
        (false, true) => Estimate::Exact {
            rows: 1,
            columns: cells,
        },
        (false, false) => Estimate::Approximate {
            rows: 1,
            columns: cells.min(SPILL_MAX_COLS),
            max_cells: cells,
        },
    }
}

/// The result size of WRAPCOLS or WRAPROWS over `cells` source cells: exact
/// for a vector source with a literal wrap count.
fn wrap_estimate(function: Function, arguments: &[Ast], is_vector: bool, cells: usize) -> Estimate {
    match static_argument(arguments, 1) {
        StaticArgument::Literal(wrap_count) if is_vector && wrap_count.trunc() >= 1.0 => {
            let (wrap, length) = wrap_extent(cells, wrap_count.trunc());
            let (rows, columns) = if function == Function::WRAPROWS {
                (length, wrap)
            } else {
                (wrap, length)
            };
            Estimate::Exact { rows, columns }
        }
        // Any wrap gives fewer than twice the source cells.
        StaticArgument::Omitted | StaticArgument::Literal(_) | StaticArgument::Computed => {
            Estimate::Approximate {
                rows: cells,
                columns: 1,
                max_cells: cells.saturating_mul(2).saturating_sub(1),
            }
        }
    }
}

pub(super) const fn produces_array(_: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    true
}

pub(super) fn shape(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    let (rows, columns) = match estimate(store, function, arguments, sheet, pass)? {
        Estimate::Exact { rows, columns } => (rows, columns),
        Estimate::Approximate {
            rows,
            columns,
            max_cells,
        } => {
            if matches!(function, Function::TOCOL | Function::TOROW) {
                (rows, columns)
            } else {
                (max_cells.min(SPILL_MAX_CELLS), 1)
            }
        }
        Estimate::Unknown => (SPILL_MAX_CELLS, 1),
    };
    ArrayShape::of(rows, columns)
}

pub(super) fn bound(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    match estimate(store, function, arguments, sheet, pass)? {
        Estimate::Exact { rows, columns } => EvalMatrix::validate_shape(rows, columns, 1, 0),
        Estimate::Approximate { max_cells, .. } => Ok(max_cells.min(SPILL_MAX_CELLS)),
        Estimate::Unknown => Ok(UNKNOWN_SIZE_PRECHARGE),
    }
}

struct Evaluation<'a, 'p> {
    store: &'a CellStore,
    args: &'a [Ast],
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    depth: usize,
}

impl Evaluation<'_, '_> {
    fn scalar(&mut self, index: usize) -> Option<Value> {
        let ast = optional_ast(self.args, index)?;
        Some(
            self.store
                .eval_ast(ast, self.sheet, self.pass, self.depth + 1),
        )
    }

    fn source(&mut self, ast: &Ast) -> Result<EvalMatrix, FormulaError> {
        if is_array_argument(ast, self.pass.shapes(self.store.name_scope(self.sheet))) {
            self.store
                .eval_matrix_arg(ast, self.sheet, self.pass, self.depth + 1)
        } else {
            let value = self
                .store
                .eval_ast(ast, self.sheet, self.pass, self.depth + 1);
            Ok(EvalMatrix::new(1, 1, vec![value]))
        }
    }

    /// The pad value; a blank stays blank, as a blank source cell does, and
    /// shows as 0 only when it spills into a cell.
    fn pad(&mut self, index: usize) -> Value {
        self.scalar(index).unwrap_or(Value::Error(FormulaError::Na))
    }
}

/// Source matrices, and the bytes that they hold while the result is built.
struct Inputs {
    matrices: Vec<EvalMatrix>,
    cells: usize,
    bytes: usize,
}

impl Inputs {
    fn read(evaluation: &mut Evaluation<'_, '_>, function: Function) -> Result<Self, FormulaError> {
        let arguments = evaluation.args;
        let mut inputs = Self {
            matrices: Vec::with_capacity(sources(function, arguments).len()),
            cells: 0,
            bytes: 0,
        };
        for ast in sources(function, arguments) {
            let Some(span) = stacked_span(function, ast) else {
                inputs.add(evaluation.source(ast)?)?;
                continue;
            };
            for &sheet in &span.sheets {
                inputs.add(evaluation.source(&span_sheet_range(span, sheet))?)?;
            }
        }
        Ok(inputs)
    }

    /// Adds one source matrix, within the spill work and byte limits.
    fn add(&mut self, matrix: EvalMatrix) -> Result<(), FormulaError> {
        let bytes = matrix.values.iter().try_fold(
            matrix
                .values
                .capacity()
                .checked_mul(size_of::<Value>())
                .ok_or(FormulaError::Num)?,
            |bytes, value| {
                bytes
                    .checked_add(match value {
                        Value::Text(text) => text.len(),
                        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
                    })
                    .ok_or(FormulaError::Num)
            },
        )?;
        self.cells = self
            .cells
            .checked_add(matrix.values.len())
            .ok_or(FormulaError::Num)?;
        self.bytes = self.bytes.checked_add(bytes).ok_or(FormulaError::Num)?;
        if self.cells > SPILL_MAX_RECOMPUTE_CELLS || self.bytes > SPILL_MAX_BYTES {
            return Err(FormulaError::Num);
        }
        self.matrices.push(matrix);
        Ok(())
    }

    /// Checks the result size against the spill and work limits, and reserves
    /// its values.
    fn reserve(&self, rows: usize, columns: usize) -> Result<Output, FormulaError> {
        let cells = EvalMatrix::validate_shape(rows, columns, 1, self.bytes)?;
        if self
            .cells
            .checked_add(cells)
            .is_none_or(|work| work > SPILL_MAX_RECOMPUTE_CELLS)
        {
            return Err(FormulaError::Num);
        }
        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        let bytes = self
            .bytes
            .checked_add(cells * size_of::<Value>())
            .ok_or(FormulaError::Num)?;
        Ok(Output { values, bytes })
    }
}

/// Counts text payloads before cloning them, while all inputs remain live.
struct Output {
    values: Vec<Value>,
    bytes: usize,
}

impl Output {
    /// Pushes `cells`, then `pad` up to `width` values.
    fn push_padded(
        &mut self,
        cells: &[Value],
        width: usize,
        pad: &Value,
    ) -> Result<(), FormulaError> {
        for value in cells {
            self.push(value)?;
        }
        for _ in cells.len()..width {
            self.push(pad)?;
        }
        Ok(())
    }

    fn push(&mut self, value: &Value) -> Result<(), FormulaError> {
        if let Value::Text(text) = value {
            self.bytes = self
                .bytes
                .checked_add(text.len())
                .ok_or(FormulaError::Num)?;
            if self.bytes > SPILL_MAX_BYTES {
                return Err(FormulaError::Num);
            }
        }
        self.values.push(value.clone());
        Ok(())
    }
}

pub(super) fn evaluate(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let EvalAt { sheet, depth } = at;
    check_arity(function, arguments)?;
    let mut evaluation = Evaluation {
        store,
        args: arguments,
        sheet,
        pass,
        depth,
    };
    let inputs = Inputs::read(&mut evaluation, function)?;
    match function {
        Function::TOCOL | Function::TOROW => flatten(&mut evaluation, function, &inputs),
        Function::WRAPCOLS | Function::WRAPROWS => wrap(&mut evaluation, function, &inputs),
        Function::EXPAND => expand(&mut evaluation, &inputs),
        Function::SORTBY => sort_by(&mut evaluation, &inputs),
        Function::HSTACK | Function::VSTACK => stack(function, &inputs),
    }
}

fn flatten(
    evaluation: &mut Evaluation<'_, '_>,
    function: Function,
    inputs: &Inputs,
) -> Result<EvalMatrix, FormulaError> {
    let ignore_code = match evaluation.scalar(1) {
        None => 0.0,
        Some(value) => number_from_value(&value)?.trunc(),
    };
    if !(0.0..=MAX_IGNORE_CODE).contains(&ignore_code) {
        return Err(FormulaError::Value);
    }
    let ignore = ignore_code as u8;
    let scan_by_column = evaluation
        .scalar(2)
        .map_or(Ok(false), |value| bool_from_value(&value))?;
    let source = &inputs.matrices[0];
    let mut values = inputs.reserve(source.values.len(), 1)?;
    for index in 0..source.values.len() {
        let position = if scan_by_column {
            (index % source.rows) * source.columns + index.div_euclid(source.rows)
        } else {
            index
        };
        let value = &source.values[position];
        let is_skipped = match value {
            Value::Blank => ignore & IGNORE_BLANKS != 0,
            Value::Error(_) => ignore & IGNORE_ERRORS != 0,
            Value::Number(_) | Value::Text(_) | Value::Bool(_) => false,
        };
        if !is_skipped {
            values.push(value)?;
        }
    }
    if values.values.is_empty() {
        return Err(CalcReason::EmptyArray.error());
    }
    let (rows, columns) = if function == Function::TOCOL {
        (values.values.len(), 1)
    } else {
        (1, values.values.len())
    };
    EvalMatrix::validate_shape(rows, columns, 1, inputs.bytes)?;
    Ok(EvalMatrix::new(rows, columns, values.values))
}

/// One SORTBY key: a row or column of values with one value per sorted item.
struct SortKey {
    values: EvalMatrix,
    is_descending: bool,
}

/// Sorts the rows (or columns) of `array` by one or more key vectors. Keys are
/// compared in order, and the sort is stable, so items with equal keys keep
/// their order. A column key sorts rows; a row key sorts columns; every key must
/// have one value per item and all keys must use the same orientation.
fn sort_by(
    evaluation: &mut Evaluation<'_, '_>,
    inputs: &Inputs,
) -> Result<EvalMatrix, FormulaError> {
    let source = &inputs.matrices[0];
    let arguments = evaluation.args;
    let mut agreed_sorts_rows = None;
    let mut keys = Vec::with_capacity(arguments.len().div_euclid(2));
    let mut work = inputs.cells;
    for by_index in (1..arguments.len()).step_by(2) {
        let by = evaluation.source(&arguments[by_index])?;
        let is_column_key = by.columns == 1 && by.rows == source.rows;
        let is_row_key = by.rows == 1 && by.columns == source.columns;
        let key_sorts_rows = match (is_column_key, is_row_key) {
            (true, _) => true,
            (false, true) => false,
            (false, false) => return Err(FormulaError::Value),
        };
        if *agreed_sorts_rows.get_or_insert(key_sorts_rows) != key_sorts_rows {
            return Err(FormulaError::Value);
        }
        let order = match evaluation.scalar(by_index + 1) {
            None => 1.0,
            Some(value) => number_from_value(&value)?.trunc(),
        };
        if order != 1.0 && order != -1.0 {
            return Err(FormulaError::Value);
        }
        work = work.checked_add(by.values.len()).ok_or(FormulaError::Num)?;
        keys.push(SortKey {
            values: by,
            is_descending: order == -1.0,
        });
    }
    let sorts_rows = agreed_sorts_rows.unwrap_or(true);
    let item_count = if sorts_rows {
        source.rows
    } else {
        source.columns
    };
    // A comparison sort reads about n·log2(n) pairs per key.
    let comparisons = item_count
        .checked_mul(item_count.max(2).ilog2() as usize)
        .and_then(|pairs| pairs.checked_mul(keys.len()))
        .ok_or(FormulaError::Num)?;
    if work.saturating_add(comparisons) > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }

    let mut error = None;
    let order = super::sorted_positions(item_count, &mut |left, right| {
        for key in &keys {
            match compare_values(&key.values.values[left], &key.values.values[right]) {
                Ok(Ordering::Equal) => {}
                Ok(ordering) if key.is_descending => return ordering.reverse(),
                Ok(ordering) => return ordering,
                Err(found) => {
                    error.get_or_insert(found);
                    return Ordering::Equal;
                }
            }
        }
        Ordering::Equal
    });
    if let Some(first_error) = error {
        return Err(first_error);
    }

    let mut output = inputs.reserve(source.rows, source.columns)?;
    for row in 0..source.rows {
        for column in 0..source.columns {
            let (from_row, from_col) = if sorts_rows {
                (order[row], column)
            } else {
                (row, order[column])
            };
            output.push(&source.values[from_row * source.columns + from_col])?;
        }
    }
    Ok(EvalMatrix::new(source.rows, source.columns, output.values))
}

fn wrap(
    evaluation: &mut Evaluation<'_, '_>,
    function: Function,
    inputs: &Inputs,
) -> Result<EvalMatrix, FormulaError> {
    let source = &inputs.matrices[0];
    // An empty cell given alone is #VALUE!: `WRAPCOLS(A1,3)` of an empty A1
    // (verified in Excel 16.0.20625).
    let is_lone_empty_cell = matches!(source.values.as_slice(), [Value::Blank]);
    if (source.rows != 1 && source.columns != 1) || is_lone_empty_cell {
        return Err(FormulaError::Value);
    }
    let wrap_count = match evaluation.scalar(1) {
        None => 0.0,
        Some(value) => number_from_value(&value)?.trunc(),
    };
    if wrap_count < 1.0 {
        return Err(FormulaError::Num);
    }
    let pad = evaluation.pad(2);
    let (wrap, length) = wrap_extent(source.values.len(), wrap_count);
    let is_by_row = function == Function::WRAPROWS;
    let (rows, columns) = if is_by_row {
        (length, wrap)
    } else {
        (wrap, length)
    };
    let mut values = inputs.reserve(rows, columns)?;
    for row in 0..rows {
        for column in 0..columns {
            let position = if is_by_row {
                row * columns + column
            } else {
                column * rows + row
            };
            values.push(source.values.get(position).unwrap_or(&pad))?;
        }
    }
    Ok(EvalMatrix::new(rows, columns, values.values))
}

/// EXPAND size: the source size when omitted or blank, `#VALUE!` below it.
fn expand_size(value: Option<Value>, source: usize) -> Result<usize, FormulaError> {
    let Some(given) = value else {
        return Ok(source);
    };
    if matches!(given, Value::Blank) {
        return Ok(source);
    }
    let requested = number_from_value(&given)?.trunc();
    if requested < source as f64 {
        return Err(FormulaError::Value);
    }
    Ok(if requested > SPILL_MAX_ROWS as f64 {
        OVERSIZED
    } else {
        requested as usize
    })
}

fn expand(
    evaluation: &mut Evaluation<'_, '_>,
    inputs: &Inputs,
) -> Result<EvalMatrix, FormulaError> {
    let source = &inputs.matrices[0];
    let rows = expand_size(evaluation.scalar(1), source.rows)?;
    let columns = expand_size(evaluation.scalar(2), source.columns)?;
    let mut values = inputs.reserve(rows, columns)?;
    let pad = evaluation.pad(3);
    for row in 0..rows {
        for column in 0..columns {
            values.push(source.get(row, column).unwrap_or(&pad))?;
        }
    }
    Ok(EvalMatrix::new(rows, columns, values.values))
}

fn stack(function: Function, inputs: &Inputs) -> Result<EvalMatrix, FormulaError> {
    let Extent { rows, columns } = stack_extent(
        function,
        inputs.matrices.iter().map(|matrix| {
            Ok(Some(Extent {
                rows: matrix.rows,
                columns: matrix.columns,
            }))
        }),
    )?
    .ok_or(FormulaError::Value)?;
    let mut values = inputs.reserve(rows, columns)?;
    let pad = Value::Error(FormulaError::Na);
    if function == Function::HSTACK {
        for row in 0..rows {
            for matrix in &inputs.matrices {
                // A matrix with fewer rows pads the rest of its columns.
                let start = row * matrix.columns;
                let cells = matrix
                    .values
                    .get(start..start + matrix.columns)
                    .unwrap_or_default();
                values.push_padded(cells, matrix.columns, &pad)?;
            }
        }
    } else {
        for matrix in &inputs.matrices {
            for row in matrix.values.chunks(matrix.columns) {
                values.push_padded(row, columns, &pad)?;
            }
        }
    }
    Ok(EvalMatrix::new(rows, columns, values.values))
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;

    #[test]
    fn live_text_buffers_respect_byte_limit() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 1_000);
        let text = "x".repeat(32_767);
        for row in 0..1_000 {
            store.set_string(sheet, row, 0, &text, 0);
        }
        store.set_formula(sheet, 0, 2, "=HSTACK(A1:A1000,A1:A1000)+0", 0);
        store.recompute(sheet);
        assert_eq!(
            store.get_cell(sheet, 0, 2).string().as_deref(),
            Some("#NUM!")
        );
    }
}
