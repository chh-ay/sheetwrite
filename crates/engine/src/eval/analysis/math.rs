//! Rounding, factorial, combinatorics, and sum-of-squares functions.

use crate::calc::Ast;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FORMULA_RECURSION_LIMIT, KIND_EMPTY, KIND_NUMBER};

use super::super::almost_whole::almost_whole;
use super::super::functions::{require_arity, FuncAccumulator, FuncValue};
use super::super::lift::ValueArgs;
use super::super::math::nearby_multiple;
use super::super::matrix::{is_range_argument, range_from_ast};
use super::super::not_loaded;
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
/// the number lists and the coefficients of SERIESSUM. FACTDOUBLE,
/// MULTINOMIAL, SERIESSUM and SQRTPI came from the Analysis ToolPak.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::SERIESSUM => ValueArgs::at(&[0, 1, 2]).of_tool_pak(),
        Function::MULTINOMIAL => ValueArgs::NONE.of_tool_pak(),
        Function::SUMSQ | Function::SUMX2MY2 | Function::SUMX2PY2 | Function::SUMXMY2 => {
            ValueArgs::NONE
        }
        Function::FACTDOUBLE | Function::SQRTPI => ValueArgs::ALL.of_tool_pak(),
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
        let reader = RangeReader::numbers(store, range, depth)?;
        if reader.is_past_edge() {
            return Ok(0.0);
        }

        let (rows, columns) = reader.shape();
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
    /// The number in a cell that `source` stores.
    fn number(
        &mut self,
        source: &SheetData,
        sheet: SheetHandle,
        row: usize,
        column: usize,
    ) -> Result<Option<f64>, FormulaError> {
        if !source.cells.is_loaded(row, column) {
            return Err(not_loaded::unread_cell());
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
    /// `None` when the sheet stores none of the cells, so all are empty.
    source: Option<&'a SheetData>,
    sheet: SheetHandle,
    row: usize,
    column: usize,
    col_start: usize,
    col_end: usize,
}

impl<'a> NumberCursor<'a> {
    fn new(store: &'a CellStore, range: CellRange, reader: &RangeReader<'_>) -> Self {
        let (_, columns) = reader.shape();
        Self {
            source: (!reader.is_past_edge()).then(|| &store.sheets[range.sheet]),
            sheet: range.sheet,
            row: range.row_start as usize,
            column: range.col_start as usize,
            col_start: range.col_start as usize,
            col_end: range.col_start as usize + columns - 1,
        }
    }

    fn number(&mut self, context: &mut RangeContext<'_, '_>) -> Result<Option<f64>, FormulaError> {
        let Some(source) = self.source else {
            return Ok(None);
        };

        let number = context.number(source, self.sheet, self.row, self.column)?;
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
    let read = |range| RangeReader::numbers(store, range, depth);
    let (left_reader, right_reader) = match (read(left_range), read(right_range)) {
        (Ok(left_reader), Ok(right_reader)) => (left_reader, right_reader),
        (Err(error), _) | (_, Err(error)) => return Some(Value::Error(error)),
    };

    match (store.array_size(left_range), store.array_size(right_range)) {
        (Ok(left_size), Ok(right_size)) if left_size.cells() != right_size.cells() => {
            return Some(Value::Error(FormulaError::Na));
        }
        // The general path adds the empty cells that one of the sheets doesn't store.
        _ if left_reader.shape() != right_reader.shape() => return None,
        _ => {}
    }

    let (rows, columns) = left_reader.shape();
    let length = rows * columns;
    if length.saturating_mul(2) > crate::types::RANGE_CELL_LIMIT as usize {
        return None;
    }
    let result = (|| {
        let mut context = RangeContext { store, pass, depth };
        let mut left_cursor = NumberCursor::new(store, left_range, &left_reader);
        let mut right_cursor = NumberCursor::new(store, right_range, &right_reader);
        let mut right_error = None;
        let mut sum = 0.0;
        let mut has_pair = false;
        for _ in 0..length {
            let left_number = left_cursor.number(&mut context)?;
            // Finish the left argument even if a right cell has already failed.
            if right_error.is_some() {
                continue;
            }
            let right_number = match right_cursor.number(&mut context) {
                Ok(number) => number,
                Err(error) => {
                    right_error = Some(error);
                    continue;
                }
            };
            if let (Some(left_value), Some(right_value)) = (left_number, right_number) {
                sum += paired_term(function, left_value, right_value);
                has_pair = true;
            }
        }
        right_error.map_or_else(|| paired_result(sum, has_pair), Err)
    })();
    Some(result.map_or_else(Value::Error, Value::number))
}

fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    match function {
        Function::FACT => {
            require_arity(values, 1, 1)?;
            let number = number_arg(values, 0, None)?;
            if number < 0.0 {
                return Err(FormulaError::Num);
            }
            factorial(almost_whole(number), false)
        }
        Function::FACTDOUBLE => double_factorial(values),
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
    let rounding = if rounds_up { f64::ceil } else { f64::floor };
    Ok(nearby_multiple(number, significance, rounding))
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
/// both are numbers; `#DIV/0!` without such a pair. An argument that is one
/// error gives it and one empty cell is `#VALUE!`; then arrays of different
/// sizes are `#N/A`, before an error among their values.
fn paired_sum(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 2, 2)?;
    let left = values.arg(0).ok_or(FormulaError::Value)?;
    let right = values.arg(1).ok_or(FormulaError::Value)?;
    for argument in [left, right] {
        if let [only] = argument {
            aggregate_number(&only.value, true)?;
        }
    }
    let is_empty_cell =
        |argument: &[FuncValue]| matches!(argument, [only] if matches!(only.value, Value::Blank));
    if is_empty_cell(left) || is_empty_cell(right) {
        return Err(FormulaError::Value);
    }
    if left.len() != right.len() {
        return Err(FormulaError::Na);
    }
    // An error on the left wins over one on the right.
    for entry in left {
        aggregate_number(&entry.value, true)?;
    }
    let mut sum = 0.0;
    let mut has_pair = false;
    for (left, right) in left.iter().zip(right) {
        // Pairs with text, logical values, or empty cells are skipped.
        let (Some(left_value), Some(right_value)) = (
            aggregate_number(&left.value, true)?,
            aggregate_number(&right.value, true)?,
        ) else {
            continue;
        };
        sum += paired_term(function, left_value, right_value);
        has_pair = true;
    }
    paired_result(sum, has_pair)
}

const fn paired_result(sum: f64, has_pair: bool) -> FormulaResult<f64> {
    if has_pair {
        Ok(sum)
    } else {
        Err(FormulaError::DivZero)
    }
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

/// FACTDOUBLE(number): TRUE and FALSE are `#VALUE!`, and -1 gives 1.
fn double_factorial(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 1, 1)?;
    if matches!(values.arg_value(0), Some(Value::Bool(_))) {
        return Err(FormulaError::Value);
    }
    let number = number_arg(values, 0, None)?.floor();
    factorial(if number == -1.0 { 0.0 } else { number }, true)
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
