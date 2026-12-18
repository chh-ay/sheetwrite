//! Matrix product, inverse, determinant, and identity matrices. Results use
//! the shape, byte, and spill limits of the built-in arrays.

use crate::calc::Ast;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::super::array::ast_produces_array;
use super::super::lift::ValueArgs;
use super::super::matrix::{EvalMatrix, SPILL_MAX_CELLS, UNKNOWN_SIZE_PRECHARGE};
use super::super::shape::ArrayShape;
use super::super::value::number_from_value;
use super::super::Shapes;
use super::super::{EvalAt, EvalPass};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    MDETERM,
    MINVERSE,
    MMULT,
    MUNIT,
}

/// MDETERM returns one number. The other functions return arrays.
pub(crate) fn produces_array(function: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    function != Function::MDETERM
}

/// The arguments of `function` that take one value: MUNIT's size, so a
/// range there runs MUNIT once for each cell and each element keeps the
/// top-left 1 of its own matrix (verified in Excel 16.0.20625). The other
/// functions take arrays.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::MUNIT => ValueArgs::at(&[0]),
        Function::MDETERM | Function::MINVERSE | Function::MMULT => ValueArgs::NONE,
    }
}

struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the function call; its arguments evaluate one level deeper.
    depth: usize,
}

impl Context<'_, '_> {
    fn number(&mut self, ast: &Ast) -> Result<f64, FormulaError> {
        number_from_value(
            &self
                .store
                .eval_ast(ast, self.sheet, self.pass, self.depth + 1),
        )
    }

    /// Reads a matrix whose cells must all be numbers. A single value is a
    /// 1×1 matrix, as Excel reads `MDETERM(5)`.
    fn numbers(&mut self, ast: &Ast) -> FormulaResult<NumberMatrix> {
        if !ast_produces_array(ast, self.pass.shapes(self.store.name_scope(self.sheet))) {
            let value = self
                .store
                .eval_ast(ast, self.sheet, self.pass, self.depth + 1);
            return Ok(NumberMatrix {
                rows: 1,
                columns: 1,
                numbers: vec![matrix_number(&value)?],
            });
        }
        let matrix = self
            .store
            .eval_matrix_arg(ast, self.sheet, self.pass, self.depth + 1)?;
        let mut numbers = Vec::new();
        numbers.try_reserve_exact(matrix.values.len())?;
        for value in &matrix.values {
            numbers.push(matrix_number(value)?);
        }
        Ok(NumberMatrix {
            rows: matrix.rows,
            columns: matrix.columns,
            numbers,
        })
    }
}

/// A matrix of numbers, row by row.
struct NumberMatrix {
    rows: usize,
    columns: usize,
    numbers: Vec<f64>,
}

/// A matrix cell as a number: text, logical values and blanks are `#VALUE!`.
const fn matrix_number(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Error(error) => Err(*error),
        Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
    }
}

pub(crate) fn evaluate_ast(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let EvalAt { sheet, depth } = at;
    let mut context = Context {
        store,
        sheet,
        pass,
        depth,
    };
    let [argument] = arguments else {
        return Value::Error(FormulaError::Value);
    };
    context
        .numbers(argument)
        .and_then(|matrix| {
            let dimension = square_dimension(matrix.rows, matrix.columns)?;
            determinant(dimension, matrix.numbers)
        })
        .map_or_else(Value::Error, Value::number)
}

pub(crate) fn shape(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    let (rows, columns) = match (function, arguments) {
        (Function::MUNIT, [dimension_ast]) => {
            let dimension = literal_dimension(dimension_ast).ok_or(FormulaError::Value)??;
            (dimension, dimension)
        }
        (Function::MINVERSE, [argument]) => {
            let ArrayShape { rows, columns, .. } = store.matrix_shape(argument, sheet, pass)?;
            let dimension = square_dimension(rows, columns)?;
            (dimension, dimension)
        }
        (Function::MMULT, [left, right]) => {
            let ArrayShape {
                rows,
                columns: inner,
                ..
            } = store.matrix_shape(left, sheet, pass)?;
            let ArrayShape {
                rows: right_rows,
                columns,
                ..
            } = store.matrix_shape(right, sheet, pass)?;
            if inner != right_rows {
                return Err(FormulaError::Value);
            }
            check_work(rows, inner, columns)?;
            (rows, columns)
        }
        _ => return Err(FormulaError::Value),
    };
    ArrayShape::of(rows, columns)
}

/// An MUNIT size that is known only after evaluation is charged once it is
/// known, like SEQUENCE.
pub(crate) fn bound(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    if let (Function::MUNIT, [dimension]) = (function, arguments) {
        if literal_dimension(dimension).is_none() {
            return Ok(UNKNOWN_SIZE_PRECHARGE);
        }
    }
    shape(store, function, arguments, sheet, pass).map(|shape| shape.cells)
}

/// Adds `factor` times each number of `right_row` to the same column of
/// `product_row`: one inner-index term of each cell of an `MMULT` row.
#[inline]
fn add_scaled_row(product_row: &mut [f64], factor: f64, right_row: &[f64]) {
    for (result, &number) in product_row.iter_mut().zip(right_row) {
        *result += factor * number;
    }
}

pub(crate) fn evaluate_matrix(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let EvalAt { sheet, depth } = at;
    let mut context = Context {
        store,
        sheet,
        pass,
        depth,
    };
    let (rows, columns, numbers) = match (function, arguments) {
        (Function::MUNIT, [dimension_ast]) => {
            let dimension = dimension_from_number(context.number(dimension_ast)?)?;
            EvalMatrix::validate_shape(dimension, dimension, 1, 0)?;
            let mut identity = zeros(dimension * dimension)?;
            for index in 0..dimension {
                identity[index * dimension + index] = 1.0;
            }
            (dimension, dimension, identity)
        }
        (Function::MINVERSE, [argument]) => {
            let NumberMatrix {
                rows,
                columns,
                numbers,
            } = context.numbers(argument)?;
            let dimension = square_dimension(rows, columns)?;
            (dimension, dimension, inverse(dimension, numbers)?)
        }
        (Function::MMULT, [left_ast, right_ast]) => {
            let NumberMatrix {
                rows,
                columns: inner,
                numbers: left,
            } = context.numbers(left_ast)?;
            let NumberMatrix {
                rows: right_rows,
                columns,
                numbers: right,
            } = context.numbers(right_ast)?;
            if inner != right_rows {
                return Err(FormulaError::Value);
            }
            check_work(rows, inner, columns)?;
            EvalMatrix::validate_shape(rows, columns, 1, 0)?;
            let mut product = zeros(rows * columns)?;
            // Start at -0.0, as an iterator sum does, so a product whose terms are all zero
            // keeps the sign a dot product would give.
            product.fill(-0.0);
            // Read each right-hand row once. Each cell still adds its terms in order of the
            // inner index.
            for (left_row, product_row) in left
                .chunks_exact(inner)
                .zip(product.chunks_exact_mut(columns))
            {
                for (&factor, right_row) in left_row.iter().zip(right.chunks_exact(columns)) {
                    add_scaled_row(product_row, factor, right_row);
                }
            }
            (rows, columns, product)
        }
        _ => return Err(FormulaError::Value),
    };
    let mut values = Vec::new();
    values.try_reserve_exact(numbers.len())?;
    for number in numbers {
        values.push(Value::number(number));
    }
    Ok(EvalMatrix::new(rows, columns, values))
}

fn literal_dimension(ast: &Ast) -> Option<Result<usize, FormulaError>> {
    let number = match ast {
        Ast::Num(number) => *number,
        Ast::Pos(inner, _) => number_literal(inner)?,
        Ast::Neg(inner, _) => -number_literal(inner)?,
        Ast::Str(_)
        | Ast::Bool(_)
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
        | Ast::Array { .. } => return None,
    };
    Some(dimension_from_number(number))
}

const fn number_literal(ast: &Ast) -> Option<f64> {
    match ast {
        Ast::Num(number) => Some(*number),
        Ast::Str(_)
        | Ast::Bool(_)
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
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. } => None,
    }
}

fn dimension_from_number(number: f64) -> Result<usize, FormulaError> {
    let dimension = number.trunc();
    if dimension < 1.0 {
        return Err(FormulaError::Value);
    }
    if dimension > SPILL_MAX_CELLS as f64 {
        return Err(FormulaError::Num);
    }
    Ok(dimension as usize)
}

fn square_dimension(rows: usize, columns: usize) -> Result<usize, FormulaError> {
    if rows != columns {
        return Err(FormulaError::Value);
    }
    check_work(rows, rows, rows)?;
    Ok(rows)
}

/// Multiply-adds one matrix function may do: a product, inverse or
/// determinant of two 1,024 × 1,024 matrices, the largest square that fits
/// in one array. Excel goes further; past this a call is #NUM!.
const MATRIX_WORK_LIMIT: usize = 1 << 30;

/// Products and eliminations take rows * inner * columns steps.
fn check_work(rows: usize, inner: usize, columns: usize) -> Result<(), FormulaError> {
    rows.checked_mul(inner)
        .and_then(|work| work.checked_mul(columns))
        .filter(|work| *work <= MATRIX_WORK_LIMIT)
        .map(|_| ())
        .ok_or(FormulaError::Num)
}

fn zeros(length: usize) -> Result<Vec<f64>, FormulaError> {
    let mut numbers = Vec::new();
    numbers.try_reserve_exact(length)?;
    numbers.resize(length, 0.0);
    Ok(numbers)
}

/// The row at or below `column` with the largest absolute value in `column`.
fn pivot_row(matrix: &[f64], dimension: usize, column: usize) -> usize {
    (column..dimension)
        .max_by(|&first, &second| {
            matrix[first * dimension + column]
                .abs()
                .total_cmp(&matrix[second * dimension + column].abs())
        })
        .unwrap_or(column)
}

fn swap_rows(matrix: &mut [f64], dimension: usize, first: usize, second: usize) {
    for column in 0..dimension {
        matrix.swap(first * dimension + column, second * dimension + column);
    }
}

/// Gaussian elimination with partial pivoting.
fn determinant(dimension: usize, mut matrix: Vec<f64>) -> Result<f64, FormulaError> {
    let mut result = 1.0;
    for column in 0..dimension {
        let pivot_index = pivot_row(&matrix, dimension, column);
        let pivot = matrix[pivot_index * dimension + column];
        if pivot == 0.0 {
            return Ok(0.0);
        }
        if pivot_index != column {
            swap_rows(&mut matrix, dimension, pivot_index, column);
            result = -result;
        }
        result *= pivot;
        let (pivot_rows, remaining_rows) = matrix.split_at_mut((column + 1) * dimension);
        let pivot_row = &pivot_rows[column * dimension..];
        for row in remaining_rows.chunks_exact_mut(dimension) {
            let factor = row[column] / pivot;
            for (number, &pivot_number) in row[column..].iter_mut().zip(&pivot_row[column..]) {
                *number -= factor * pivot_number;
            }
        }
    }
    if result.is_finite() {
        Ok(result)
    } else {
        Err(FormulaError::Num)
    }
}

/// Gauss-Jordan elimination with partial pivoting. A singular matrix is #NUM!.
fn inverse(dimension: usize, mut matrix: Vec<f64>) -> Result<Vec<f64>, FormulaError> {
    let mut result = zeros(dimension * dimension)?;
    for index in 0..dimension {
        result[index * dimension + index] = 1.0;
    }
    for column in 0..dimension {
        let pivot_index = pivot_row(&matrix, dimension, column);
        if pivot_index != column {
            swap_rows(&mut matrix, dimension, pivot_index, column);
            swap_rows(&mut result, dimension, pivot_index, column);
        }
        let pivot = matrix[column * dimension + column];
        if pivot == 0.0 {
            return Err(FormulaError::Num);
        }
        let (matrix_before, matrix_pivot_and_after) = matrix.split_at_mut(column * dimension);
        let (matrix_pivot, matrix_after) = matrix_pivot_and_after.split_at_mut(dimension);
        let (result_before, result_pivot_and_after) = result.split_at_mut(column * dimension);
        let (result_pivot, result_after) = result_pivot_and_after.split_at_mut(dimension);
        for (number, inverse_number) in matrix_pivot.iter_mut().zip(result_pivot.iter_mut()) {
            *number /= pivot;
            *inverse_number /= pivot;
        }
        // Disjoint row slices borrow the pivot without copying it for each row.
        for (row, inverse_row) in matrix_before
            .chunks_exact_mut(dimension)
            .chain(matrix_after.chunks_exact_mut(dimension))
            .zip(
                result_before
                    .chunks_exact_mut(dimension)
                    .chain(result_after.chunks_exact_mut(dimension)),
            )
        {
            let factor = row[column];
            for ((number, &pivot_number), (inverse_number, &inverse_pivot_number)) in row
                .iter_mut()
                .zip(matrix_pivot.iter())
                .zip(inverse_row.iter_mut().zip(result_pivot.iter()))
            {
                *number -= factor * pivot_number;
                *inverse_number -= factor * inverse_pivot_number;
            }
        }
    }
    if result.iter().all(|number| number.is_finite()) {
        Ok(result)
    } else {
        Err(FormulaError::Num)
    }
}
