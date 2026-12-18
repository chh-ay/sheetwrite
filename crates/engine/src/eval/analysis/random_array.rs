//! RANDARRAY: an array of uniform random numbers, drawn from the store's
//! generator like RAND, so it recalculates whenever RAND does.

use crate::calc::Ast;
use crate::convert::excel_integer;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::super::calc_reason::CalcReason;
use super::super::matrix::{optional_ast, EvalMatrix};
use super::super::random::draw_between;
use super::super::shape::ArrayShape;
use super::super::value::{bool_from_value, number_from_value};
use super::super::Shapes;
use super::super::{EvalAt, EvalPass};
use crate::formula_slots::{FormulaResults, FormulaWork};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    RANDARRAY,
}

const MAX_ARGUMENTS: usize = 5;

/// RANDARRAY always returns an array: `TYPE(RANDARRAY())` is 64 in Excel.
pub(crate) const fn produces_array(_: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    true
}

/// The largest row count; a larger one is `#VALUE!`. A column count past
/// the sheet is `#SPILL!` instead, after every other check.
const MAX_ROWS: f64 = 1_048_576.0;
const MAX_COLUMNS: f64 = 16_384.0;

/// Row and column counts as Excel checks them: a negative count is
/// `#VALUE!`, then too many rows, then a count that drops to zero is
/// `#CALC!`. The fraction is dropped.
fn counts(rows: f64, columns: f64) -> FormulaResult<(f64, f64)> {
    if rows < 0.0 || columns < 0.0 || rows.trunc() > MAX_ROWS {
        return Err(FormulaError::Value);
    }
    if rows < 1.0 || columns < 1.0 {
        return Err(CalcReason::EmptyArray.error());
    }
    Ok((rows.trunc(), columns.trunc()))
}

/// The array of `rows` by `columns`, both checked by [`counts`].
fn array_shape(rows: f64, columns: f64) -> FormulaResult<ArrayShape> {
    if columns > MAX_COLUMNS {
        return Err(FormulaError::Spill);
    }
    ArrayShape::of(
        usize::try_from(excel_integer(rows)?)?,
        usize::try_from(excel_integer(columns)?)?,
    )
}

/// The shape of the result, from its arguments read in a workspace of its
/// own, without drawing.
pub(crate) fn shape(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    outer: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    let affected = FormulaWork::default();
    let mut results = FormulaResults::default();
    results.swap_scratch(outer.results);
    let mut pass = EvalPass {
        affected: &affected,
        results: &mut results,
    };
    let checked = checked_request(store, arguments, EvalAt::new(sheet, 0), &mut pass);
    results.swap_scratch(outer.results);

    // Cells this formula reads may not be recalculated yet, so an error here
    // is not the result; the evaluation that follows gives it.
    Ok(checked
        .and_then(|request| array_shape(request.rows, request.columns))
        .unwrap_or(ArrayShape::CELL))
}

pub(crate) fn bound(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    shape(store, function, arguments, sheet, pass).map(|shape| shape.cells)
}

/// The arguments, read left to right; the first one that is an error or
/// cannot be read as its type is the result.
struct Request {
    rows: f64,
    columns: f64,
    min: f64,
    max: f64,
    whole: bool,
}

fn request(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<Request> {
    let EvalAt { sheet, depth } = at;
    let mut number = |index: usize, default: f64| {
        optional_ast(arguments, index).map_or(Ok(default), |ast| {
            number_from_value(&store.eval_ast(ast, sheet, pass, depth + 1))
        })
    };
    let rows = number(0, 1.0)?;
    let columns = number(1, 1.0)?;
    let min = number(2, 0.0)?;
    let max = number(3, 1.0)?;
    let whole = optional_ast(arguments, 4).map_or(Ok(false), |ast| {
        bool_from_value(&store.eval_ast(ast, sheet, pass, depth + 1))
    })?;
    Ok(Request {
        rows,
        columns,
        min,
        max,
        whole,
    })
}

/// The arguments with every check before the column limit applied, their
/// row and column counts made whole.
fn checked_request(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<Request> {
    if arguments.len() > MAX_ARGUMENTS {
        return Err(FormulaError::Value);
    }
    let Request {
        rows,
        columns,
        min,
        max,
        whole,
    } = request(store, arguments, at, pass)?;
    let (whole_rows, whole_columns) = counts(rows, columns)?;
    if min > max || (whole && (min.fract() != 0.0 || max.fract() != 0.0)) {
        return Err(FormulaError::Value);
    }
    Ok(Request {
        rows: whole_rows,
        columns: whole_columns,
        min,
        max,
        whole,
    })
}

/// One element: `@RANDARRAY(2,2)` draws the whole array and keeps its first value.
pub(crate) fn evaluate_ast(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    evaluate_matrix(store, function, arguments, at, pass)
        .map_or_else(Value::Error, EvalMatrix::into_first)
}

/// A number from `min` to `max`: below `max` for a decimal, any whole number
/// of the interval for a whole one. Bounds too far apart for their
/// difference to be a number blend the two ends instead.
fn draw(unit: f64, min: f64, max: f64, whole: bool) -> FormulaResult<f64> {
    let span = max - min;
    if span.is_finite() {
        return if whole {
            draw_between(unit, min, max)
        } else {
            Ok(min + span * unit)
        };
    }
    let blended = min * (1.0 - unit) + max * unit;
    // `max` and `min` rather than `clamp`, whose panic message would link
    // float formatting into the engine.
    Ok(if whole {
        blended.floor().max(min).min(max)
    } else {
        blended
    })
}

pub(crate) fn evaluate_matrix(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let Request {
        rows,
        columns,
        min,
        max,
        whole,
    } = checked_request(store, arguments, at, pass)?;
    let ArrayShape {
        rows: shape_rows,
        columns: shape_columns,
        cells,
    } = array_shape(rows, columns)?;

    let mut values = Vec::new();
    values.try_reserve_exact(cells)?;
    for _ in 0..cells {
        values.push(Value::number(draw(
            store.random.next_unit(),
            min,
            max,
            whole,
        )?));
    }
    Ok(EvalMatrix::new(shape_rows, shape_columns, values))
}
