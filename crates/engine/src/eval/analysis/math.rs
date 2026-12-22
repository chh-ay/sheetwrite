//! Rounding, factorial, combinatorics, and sum-of-squares functions.

use crate::calc::Ast;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FORMULA_RECURSION_LIMIT, KIND_EMPTY, KIND_NUMBER};

use super::super::functions::{require_arity, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::matrix::{is_range_argument, range_from_ast};
use super::super::range_reader::RangeReader;
use super::super::value::{aggregate_number, whole_number_operand};
use super::super::{EvalAt, EvalPass};
use super::arguments::number_arg;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(
        non_camel_case_types,
        clippy::upper_case_acronyms,
        reason = "variants spell the Excel names, with `_` for `.`"
    )]
    CEILING_MATH = "CEILING.MATH",
    COMBIN,
    COMBINA,
    FACT,
    FACTDOUBLE,
    FLOOR_MATH = "FLOOR.MATH",
    MULTINOMIAL,
    PERMUT,
    PERMUTATIONA,
    SERIESSUM,
    SQRTPI,
    SUMSQ,
    SUMX2MY2,
    SUMX2PY2,
    SUMXMY2,
}

/// The arguments of `function` that take one value: every argument, except
/// the number lists and the coefficients of SERIESSUM. FACTDOUBLE, SERIESSUM
/// and SQRTPI came from the Analysis ToolPak, so a range there is refused.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::SERIESSUM => ValueArgs::at(&[0, 1, 2]).refusing_ranges(),
        Function::MULTINOMIAL
        | Function::SUMSQ
        | Function::SUMX2MY2
        | Function::SUMX2PY2
        | Function::SUMXMY2 => ValueArgs::NONE,
        Function::FACTDOUBLE | Function::SQRTPI => ValueArgs::ALL.refusing_ranges(),
        Function::CEILING_MATH
        | Function::COMBIN
        | Function::COMBINA
        | Function::FACT
        | Function::FLOOR_MATH
        | Function::PERMUT
        | Function::PERMUTATIONA => ValueArgs::ALL,
    }
}

/// Functions whose arguments are number lists. See
/// [`super::Family::reference_cells`] for what this changes.
pub(crate) const fn reads_cells_as_references(function: Function) -> bool {
    matches!(function, Function::MULTINOMIAL | Function::SUMSQ)
}

/// The largest arguments whose results are finite IEEE doubles.
const MAX_FACTORIAL_ARGUMENT: f64 = 170.0;
const MAX_DOUBLE_FACTORIAL_ARGUMENT: f64 = 300.0;

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    calculate(function, values).map_or_else(Value::Error, Value::number)
}

/// SUMSQ of one range reference, read cell by cell without a value list: a number cell is
/// read directly, any other cell is evaluated. `None` when the argument is not a range, so
/// the caller takes the general path.
pub(in crate::eval) fn streamed_sum_squares(
    store: &CellStore,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
    depth: usize,
) -> Option<EvalResult> {
    let [argument] = arguments else {
        return None;
    };
    // Scalar cells and let slots keep the accumulator's coercion rules.
    let names = store.name_scope(sheet);
    if !is_range_argument(argument, names) {
        return None;
    }
    let range = range_from_ast(argument, names)?;
    let result = (|| {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }
        let (rows, columns) = RangeReader::numbers(store, range, depth)?.shape();
        let source_sheet = &store.sheets[range.sheet];
        let mut context = RangeContext { store, pass, depth };
        let mut sum = 0.0;
        for row in range.row_start as usize..range.row_start as usize + rows {
            for column in range.col_start as usize..range.col_start as usize + columns {
                // A cell that is not a number adds nothing: the squares are
                // never below zero, so adding zero leaves the sum as it is.
                let found = context.number(source_sheet, range.sheet, row, column)?;
                sum += found.map_or(0.0, |number| number * number);
            }
        }
        Ok(sum)
    })();
    Some(result.map_or_else(Value::Error, Value::number))
}

struct RangeContext<'a, 'p> {
    store: &'a CellStore,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the function call; the cells it reads evaluate one level deeper.
    depth: usize,
}

impl RangeContext<'_, '_> {
    fn number(
        &mut self,
        source: &SheetData,
        sheet: SheetHandle,
        row: usize,
        column: usize,
    ) -> Result<Option<f64>, FormulaError> {
        if !source.cells.is_loaded(row, column) {
            return Err(FormulaError::Loading);
        }
        let index = source.cells.index(row, column);
        match source.cells.kind_at(index) {
            KIND_EMPTY => Ok(None),
            KIND_NUMBER => {
                let number = source.cells.num_at(index);
                if !number.is_finite() || self.depth + 1 > FORMULA_RECURSION_LIMIT {
                    return Err(FormulaError::Num);
                }
                Ok(Some(number))
            }
            _ => aggregate_number(
                &self
                    .store
                    .eval_at(EvalAt::new(sheet, self.depth + 1), row, column, self.pass),
                true,
            ),
        }
    }
}

/// Walks a range in row-major order. It does not check the end: callers read at
/// most the range length that `RangeReader` validated.
struct NumberCursor<'a> {
    source: &'a SheetData,
    sheet: SheetHandle,
    row: usize,
    column: usize,
    col_start: usize,
    col_end: usize,
}

impl<'a> NumberCursor<'a> {
    fn new(store: &'a CellStore, range: CellRange, columns: usize) -> Self {
        Self {
            source: &store.sheets[range.sheet],
            sheet: range.sheet,
            row: range.row_start as usize,
            column: range.col_start as usize,
            col_start: range.col_start as usize,
            col_end: range.col_start as usize + columns - 1,
        }
    }

    fn number(&mut self, context: &mut RangeContext<'_, '_>) -> Result<Option<f64>, FormulaError> {
        let number = context.number(self.source, self.sheet, self.row, self.column)?;
        self.column += 1;
        if self.column > self.col_end {
            self.column = self.col_start;
            self.row += 1;
        }
        Ok(number)
    }
}

/// Read both references directly, preserving left-before-right error precedence.
pub(in crate::eval) fn streamed_paired_squares(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Option<EvalResult> {
    let EvalAt { sheet, depth } = at;
    let [left, right] = arguments else {
        return None;
    };
    let names = store.name_scope(sheet);
    if !arguments
        .iter()
        .all(|argument| is_range_argument(argument, names))
    {
        return None;
    }
    let left_range = range_from_ast(left, names)?;
    let right_range = range_from_ast(right, names)?;
    if depth > FORMULA_RECURSION_LIMIT {
        return Some(Value::Error(FormulaError::Num));
    }
    let (left_rows, left_cols) = match RangeReader::numbers(store, left_range, depth) {
        Ok(reader) => reader.shape(),
        Err(error) => return Some(Value::Error(error)),
    };
    let right_shape = RangeReader::numbers(store, right_range, depth).map(|reader| reader.shape());
    let left_length = left_rows * left_cols;
    let right_length = right_shape
        .as_ref()
        .map_or(0, |&(rows, columns)| rows * columns);
    if left_length.saturating_add(right_length) > crate::types::RANGE_CELL_LIMIT as usize {
        return None;
    }
    let result = (|| {
        let mut context = RangeContext { store, pass, depth };
        let mut left_cursor = NumberCursor::new(store, left_range, left_cols);
        let mut right_cursor = right_shape
            .as_ref()
            .ok()
            .map(|&(_, columns)| NumberCursor::new(store, right_range, columns));
        let mut right_error = right_shape.as_ref().err().copied();
        let mut sum = 0.0;
        for index in 0..left_length {
            let left_number = left_cursor.number(&mut context)?;
            // Finish the left argument even if a right cell has already failed.
            let right_read = right_cursor
                .as_mut()
                .filter(|_| right_error.is_none() && index < right_length)
                .map(|cursor| cursor.number(&mut context));
            let right_number = match right_read {
                Some(Ok(number)) => number,
                Some(Err(error)) => {
                    right_error = Some(error);
                    None
                }
                None => None,
            };
            if let (Some(left_value), Some(right_value)) = (left_number, right_number) {
                sum += paired_term(function, left_value, right_value);
            }
        }
        if let Some(error) = right_error {
            return Err(error);
        }
        // Shape errors follow cell errors, including any unpaired right cells.
        if let Some(cursor) = right_cursor.as_mut() {
            for _ in left_length..right_length {
                cursor.number(&mut context)?;
            }
        }
        if left_length != right_length {
            return Err(FormulaError::Na);
        }
        Ok(sum)
    })();
    Some(result.map_or_else(Value::Error, Value::number))
}

fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    match function {
        Function::FACT | Function::FACTDOUBLE => {
            require_arity(values, 1, 1)?;
            factorial(
                number_arg(values, 0, None)?,
                function == Function::FACTDOUBLE,
            )
        }
        Function::SQRTPI => sqrt_pi(values),
        Function::CEILING_MATH | Function::FLOOR_MATH => {
            round_math(values, function == Function::CEILING_MATH)
        }
        Function::COMBIN => {
            let (total, chosen) = choice_counts(values)?;
            combinations(total, chosen)
        }
        Function::COMBINA => {
            let (total, chosen) = choice_counts(values)?;
            if total != 0.0 {
                combinations(total + chosen - 1.0, chosen)
            } else if chosen == 0.0 {
                Ok(1.0)
            } else {
                Err(FormulaError::Num)
            }
        }
        Function::PERMUT => {
            let (total, chosen) = choice_counts(values)?;
            permutations(total, chosen)
        }
        Function::PERMUTATIONA => choice_counts(values).map(|(total, chosen)| total.powf(chosen)),
        Function::SUMSQ => sum_squares(values),
        Function::MULTINOMIAL => multinomial(values),
        Function::SUMX2MY2 | Function::SUMX2PY2 | Function::SUMXMY2 => paired_sum(function, values),
        Function::SERIESSUM => series_sum(values),
    }
}

/// SQRTPI(number): the square root of number × π; `#NUM!` below zero.
fn sqrt_pi(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 1, 1)?;
    let number = number_arg(values, 0, None)?;
    if number < 0.0 {
        return Err(FormulaError::Num);
    }
    Ok((number * std::f64::consts::PI).sqrt())
}

/// CEILING.MATH or FLOOR.MATH(number, [significance], [mode]): a nonzero
/// mode turns the rounding direction around for negative numbers.
fn round_math(values: &FuncAccumulator, is_ceiling: bool) -> FormulaResult<f64> {
    require_arity(values, 1, 3)?;
    let number = number_arg(values, 0, None)?;
    let significance = number_arg(values, 1, Some(1.0))?.abs();
    let reverses_negative = number_arg(values, 2, Some(0.0))? != 0.0;
    if significance == 0.0 {
        return Ok(0.0);
    }
    let rounds_up = is_ceiling != (number < 0.0 && reverses_negative);
    let multiples = number / significance;
    Ok(if rounds_up {
        multiples.ceil()
    } else {
        multiples.floor()
    } * significance)
}

/// SUMSQ(number, ...).
fn sum_squares(values: &FuncAccumulator) -> FormulaResult<f64> {
    if values.arg_count() == 0 {
        return Err(FormulaError::Value);
    }
    let mut result = 0.0;
    for entry in values.entries() {
        if let Some(number) = aggregate_number(&entry.value, entry.from_range)? {
            result += number * number;
        }
    }
    Ok(result)
}

/// MULTINOMIAL(number, ...): the factorial of the sum over the product of
/// the factorials, built as a product of combinations; `#NUM!` below zero.
fn multinomial(values: &FuncAccumulator) -> FormulaResult<f64> {
    if values.arg_count() == 0 {
        return Err(FormulaError::Value);
    }
    if values.arg_missing(0) {
        return Err(FormulaError::Na);
    }
    let mut total = 0.0;
    let mut result = 1.0;
    for entry in values.entries() {
        if let Some(number) = whole_number_operand(&entry.value)? {
            if number < 0.0 {
                return Err(FormulaError::Num);
            }
            let whole = number.trunc();
            total += whole;
            result *= combinations(total, whole)?;
        }
    }
    Ok(result)
}

/// SUMX2MY2, SUMX2PY2 or `SUMXMY2(array_x, array_y)` over the pairs where
/// both are numbers; `#N/A` for arrays of different sizes.
fn paired_sum(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 2, 2)?;
    let left = values.arg(0).ok_or(FormulaError::Value)?;
    let right = values.arg(1).ok_or(FormulaError::Value)?;
    if left.len() != right.len() {
        return Err(FormulaError::Na);
    }
    let mut sum = 0.0;
    for (left, right) in left.iter().zip(right) {
        // Pairs with text, logical values, or empty cells are skipped.
        let (Some(left_value), Some(right_value)) = (
            aggregate_number(&left.value, true)?,
            aggregate_number(&right.value, true)?,
        ) else {
            continue;
        };
        sum += paired_term(function, left_value, right_value);
    }
    Ok(sum)
}

/// SERIESSUM(x, n, m, coefficients): Σ coefficient × x^(n + index × m).
fn series_sum(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 4, 4)?;
    let base = number_arg(values, 0, None)?;
    let first_power = number_arg(values, 1, None)?;
    let power_step = number_arg(values, 2, None)?;
    let coefficients = values.arg(3).ok_or(FormulaError::Value)?;
    let mut sum = 0.0;
    for (index, coefficient_cell) in coefficients.iter().enumerate() {
        let coefficient = match coefficient_cell.value {
            Value::Number(number) => number,
            Value::Error(error) => return Err(error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => return Err(FormulaError::Value),
        };
        let power = first_power + index as f64 * power_step;
        // Each term is x^power as POWER gives it: 0^0 is #NUM!
        // (verified in Excel 16.0.20625).
        if base == 0.0 && power == 0.0 {
            return Err(FormulaError::Num);
        }
        sum += coefficient * base.powf(power);
    }
    Ok(sum)
}

/// The item count and the chosen count of COMBIN, COMBINA, PERMUT and
/// PERMUTATIONA.
type Choice = (f64, f64);

/// Reads the [`Choice`] arguments. Each one is truncated, and a negative one
/// is `#NUM!`.
fn choice_counts(values: &FuncAccumulator) -> Result<Choice, FormulaError> {
    require_arity(values, 2, 2)?;
    let total = number_arg(values, 0, None)?.trunc();
    let chosen = number_arg(values, 1, None)?.trunc();
    if total < 0.0 || chosen < 0.0 {
        return Err(FormulaError::Num);
    }
    Ok((total, chosen))
}

/// One pair's term of SUMX2MY2, SUMX2PY2 or SUMXMY2.
fn paired_term(function: Function, left: f64, right: f64) -> f64 {
    if function == Function::SUMX2MY2 {
        left * left - right * right
    } else if function == Function::SUMX2PY2 {
        left * left + right * right
    } else {
        (left - right) * (left - right)
    }
}

fn factorial(number: f64, double: bool) -> FormulaResult<f64> {
    let limit = if double {
        MAX_DOUBLE_FACTORIAL_ARGUMENT
    } else {
        MAX_FACTORIAL_ARGUMENT
    };
    if !(0.0..=limit).contains(&number.trunc()) {
        return Err(FormulaError::Num);
    }
    let step = if double { 2 } else { 1 };
    let mut factor = number.trunc() as usize;
    let mut result = 1.0;
    while factor > 1 {
        result *= factor as f64;
        factor -= step;
    }
    Ok(result)
}

/// Every factor is at least 1, and after k steps the product is at least C(2k, k). So the
/// loop ends, or overflows to #NUM!, within about 515 steps.
fn combinations(total: f64, picked: f64) -> FormulaResult<f64> {
    if picked > total {
        return Err(FormulaError::Num);
    }
    let chosen = picked.min(total - picked);
    let mut result = 1.0;
    for step in 1..=chosen as usize {
        result *= (total - chosen + step as f64) / step as f64;
        if !result.is_finite() {
            return Err(FormulaError::Num);
        }
    }
    Ok(result.round())
}

fn permutations(total: f64, chosen: f64) -> FormulaResult<f64> {
    if total == 0.0 || chosen > total {
        return Err(FormulaError::Num);
    }
    let mut result = 1.0;
    for step in 0..chosen as usize {
        result *= total - step as f64;
        if !result.is_finite() {
            return Err(FormulaError::Num);
        }
    }
    Ok(result)
}
