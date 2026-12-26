//! RANDARRAY draws from the store's generator like RAND, so it recalculates whenever RAND does.

use crate::convert::excel_integer;
use crate::formula::Ast;
use crate::formula::SHEET_COLS;
use crate::formula::SHEET_ROWS;
use crate::store::CellStore;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;
use crate::value::types::Value;

use super::super::almost_whole::almost_whole;
use super::super::calc_reason::CalcReason;
use super::super::matrix::{optional_ast, EvalMatrix};
use super::super::random::draw_between;
use super::super::value::{bool_from_value, number_from_value};
use super::super::{EvalAt, EvalPass, Shapes};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    RANDARRAY,
}

const MAX_ARGUMENTS: usize = 5;

pub(crate) const fn produces_array(_: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    true
}

/// The checks run in Excel's order: a negative count is `#VALUE!`, then too many rows, then a count
/// that drops to zero is `#CALC!`. A hair below a whole number is that number. Too many columns are
/// `#SPILL!`, after every other check.
fn counts(rows: f64, columns: f64) -> FormulaResult<(f64, f64)> {
    if rows < 0.0 || columns < 0.0 {
        return Err(FormulaError::Value);
    }
    let (whole_rows, whole_columns) = (almost_whole(rows), almost_whole(columns));
    if whole_rows > f64::from(SHEET_ROWS) {
        return Err(FormulaError::Value);
    }
    if whole_rows < 1.0 || whole_columns < 1.0 {
        return Err(CalcReason::EmptyArray.error());
    }
    Ok((whole_rows, whole_columns))
}

/// The arguments are read left to right; the first one that is an error or cannot be read as its
/// type is the result.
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

/// Makes every check before the column limit.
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

/// `@RANDARRAY(2,2)` draws the whole array and keeps its first value.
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

/// A decimal is below `max`, and a whole number is any of the interval. Bounds too far apart for
/// their difference to be a number blend the two ends instead.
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
    if columns > f64::from(SHEET_COLS) {
        return Err(FormulaError::Spill);
    }

    let row_count = usize::try_from(excel_integer(rows)?)?;
    let column_count = usize::try_from(excel_integer(columns)?)?;
    let cells = EvalMatrix::validate_shape(row_count, column_count, 1, 0)?;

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
    Ok(EvalMatrix::new(row_count, column_count, values))
}
