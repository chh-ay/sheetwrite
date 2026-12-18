//! Least-squares arrays, FREQUENCY, MODE.MULT, PROB and legacy statistical names.

use super::super::array::{ast_produces_array, Shapes};
use super::super::functions::{numeric_entries, require_arity, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::matrix::{optional_ast, EvalMatrix, SPILL_MAX_RECOMPUTE_CELLS};
use super::super::shape::{ArrayShape, Extent};
use super::super::statistics;
use super::super::value::{aggregate_number, bool_from_value};
use super::super::{EvalAt, EvalPass};
use super::arguments::number_arg;
use super::descriptive;
use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value, MAX_FUNCTION_ARGS};
use std::cmp::Ordering;

family_functions! {
    #[expect(
        non_camel_case_types,
        clippy::upper_case_acronyms,
        reason = "variants spell the Excel names, with `_` for `.`"
    )]
    FREQUENCY,
    GROWTH,
    LINEST,
    LOGEST,
    MODE_MULT = "MODE.MULT",
    PERCENTILE,
    PERCENTRANK,
    PROB,
    QUARTILE,
    RANK,
    TREND,
}

/// The arguments of `function` that take one value: `k` of PERCENTILE, `quart` of
/// QUARTILE, `x` and the significance of PERCENTRANK, and the number and order of
/// RANK. The other functions return arrays of their own or read whole ranges.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::PERCENTILE | Function::QUARTILE => ValueArgs::at(&[1]),
        Function::PERCENTRANK => ValueArgs::at(&[1, 2]),
        Function::RANK => ValueArgs::at(&[0, 2]),
        Function::FREQUENCY
        | Function::GROWTH
        | Function::LINEST
        | Function::LOGEST
        | Function::MODE_MULT
        | Function::PROB
        | Function::TREND => ValueArgs::NONE,
    }
}

/// PERCENTILE, QUARTILE and PERCENTRANK read their data as PERCENTILE.INC
/// does: text in a one-cell reference is skipped, so `PERCENTILE(A1,0.3)` is
/// #NUM! when A1 holds text (verified in Excel 16.0.20625). See
/// [`super::Family::reference_cells`].
pub(crate) const fn reads_cells_as_references(function: Function) -> bool {
    matches!(
        function,
        Function::PERCENTILE | Function::QUARTILE | Function::PERCENTRANK
    )
}

const STATS_ROWS: usize = 5;
const PROBABILITY_TOLERANCE: f64 = 1e-12;
const QR_DEPENDENCE_FACTOR: f64 = 64.0;
const QR_WORK_PER_CELL: usize = 4;
const LINEST_MAX_ARGS: usize = 4;
const FREQUENCY_ARGS: usize = 2;

/// The legacy names use the same rules as their current names. The array
/// functions evaluate through the array hooks only.
pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    let current = match function {
        Function::PERCENTILE => Func::PercentileInc,
        Function::QUARTILE => Func::QuartileInc,
        Function::RANK => Func::RankEq,
        Function::PERCENTRANK => {
            return descriptive::evaluate(descriptive::Function::PERCENTRANK_INC, values)
        }
        Function::PROB => return probability(values).map_or_else(Value::Error, Value::number),
        Function::FREQUENCY
        | Function::GROWTH
        | Function::LINEST
        | Function::LOGEST
        | Function::MODE_MULT
        | Function::TREND => return Value::Error(FormulaError::Name),
    };
    statistics::apply(current, values).unwrap_or(Value::Error(FormulaError::Name))
}

fn probability(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 4)?;
    let outcomes = numeric_entries(values.arg(0).unwrap_or_default())?;
    let probabilities = numeric_entries(values.arg(1).unwrap_or_default())?;
    if outcomes.len() != probabilities.len() {
        return Err(FormulaError::Na);
    }
    if probabilities.is_empty()
        || probabilities
            .iter()
            .any(|&probability| probability <= 0.0 || probability > 1.0)
        || (probabilities.iter().sum::<f64>() - 1.0).abs() > PROBABILITY_TOLERANCE
    {
        return Err(FormulaError::Num);
    }
    let lower = number_arg(values, 2, Some(0.0))?;
    let upper = number_arg(values, 3, Some(lower))?;
    Ok(outcomes
        .iter()
        .zip(&probabilities)
        .filter(|(outcome, _)| **outcome >= lower && **outcome <= upper)
        .map(|(_, probability)| probability)
        .sum())
}

pub(crate) const fn produces_array(function: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    matches!(
        function,
        Function::FREQUENCY
            | Function::GROWTH
            | Function::LINEST
            | Function::LOGEST
            | Function::MODE_MULT
            | Function::TREND
    )
}

fn argument_shape(
    store: &CellStore,
    ast: &Ast,
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    match ast {
        Ast::Num(_) | Ast::Bool(_) | Ast::Str(_) | Ast::Error(_) => Ok(ArrayShape::CELL),
        // A scalar expression such as 1/0 or A1*2 gives one value; its
        // error, if any, appears when it is evaluated.
        _ if !is_reference(ast, store.name_scope(sheet))
            && !ast_produces_array(ast, pass.shapes(store.name_scope(sheet))) =>
        {
            Ok(ArrayShape::CELL)
        }
        Ast::Missing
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
        | Ast::Array { .. } => store.matrix_shape(ast, sheet, pass),
    }
}

/// Returns an upper bound of the result shape without evaluating arguments.
/// FREQUENCY ignores bins that are not numbers, and the LINEST `stats` argument
/// can be a formula, so the evaluated result can be smaller.
pub(crate) fn shape(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    let (rows, columns) = if function == Function::FREQUENCY {
        if arguments.len() != FREQUENCY_ARGS {
            return Err(FormulaError::Value);
        }
        let data_cells = argument_shape(store, &arguments[0], sheet, pass)?.cells;
        let bin_cells = argument_shape(store, &arguments[1], sheet, pass)?.cells;
        validate_frequency_resources(data_cells, bin_cells)?;
        (bin_cells + 1, 1)
    } else if function == Function::MODE_MULT {
        if arguments.is_empty() || arguments.len() > MAX_FUNCTION_ARGS {
            return Err(FormulaError::Value);
        }
        let mut cells = 0usize;
        for argument in arguments {
            let arg_cells = argument_shape(store, argument, sheet, pass)?.cells;
            cells = cells.checked_add(arg_cells).ok_or(FormulaError::Num)?;
        }
        validate_mode_resources(cells)?;
        // A mode occurs at least twice, so at most half of the values are modes.
        (cells.div_euclid(2).max(1), 1)
    } else {
        if arguments.is_empty() || arguments.len() > LINEST_MAX_ARGS {
            return Err(FormulaError::Value);
        }
        let known_y = argument_shape(store, &arguments[0], sheet, pass)?;
        let known_x = optional_ast(arguments, 1)
            .map_or(Ok(known_y), |ast| argument_shape(store, ast, sheet, pass))?;
        let predictors =
            predictor_count(known_y.rows, known_y.columns, known_x.rows, known_x.columns)?;
        validate_fit_resources(known_y.cells, predictors)?;
        if function == Function::LINEST || function == Function::LOGEST {
            (statistics_rows_bound(arguments), predictors + 1)
        } else if let Some(ast) = optional_ast(arguments, 2) {
            let new = argument_shape(store, ast, sheet, pass)?;
            let output = prediction_shape(predictors, known_y.columns == 1, new.rows, new.columns)?;
            validate_prediction_resources(
                known_y.cells + known_x.cells,
                new.rows,
                new.columns,
                new.cells,
            )?;
            (output.rows, output.columns)
        } else {
            (known_y.rows, known_y.columns)
        }
    };
    ArrayShape::of(rows, columns)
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

fn statistics_rows_bound(arguments: &[Ast]) -> usize {
    match optional_ast(arguments, 3) {
        None | Some(Ast::Bool(false)) => 1,
        Some(Ast::Num(number)) if *number == 0.0 => 1,
        Some(_) => STATS_ROWS,
    }
}

/// One predictor maps each cell of `new_x` to one result. More predictors use
/// one `new_x` row (vertical data) or column (horizontal data) per result.
const fn prediction_shape(
    predictors: usize,
    is_vertical: bool,
    new_rows: usize,
    new_cols: usize,
) -> FormulaResult<Extent> {
    if predictors == 1 {
        Ok(Extent {
            rows: new_rows,
            columns: new_cols,
        })
    } else if is_vertical {
        if new_cols == predictors {
            Ok(Extent {
                rows: new_rows,
                columns: 1,
            })
        } else {
            Err(FormulaError::Ref)
        }
    } else if new_rows == predictors {
        Ok(Extent {
            rows: 1,
            columns: new_cols,
        })
    } else {
        Err(FormulaError::Ref)
    }
}

fn validate_prediction_resources(
    input_cells: usize,
    new_rows: usize,
    new_cols: usize,
    new_cells: usize,
) -> Result<(), FormulaError> {
    if new_cells > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }
    let input_bytes = input_cells
        .checked_add(new_cells)
        .and_then(|cells| cells.checked_mul(size_of::<Value>()))
        .ok_or(FormulaError::Num)?;
    EvalMatrix::validate_shape(new_rows, new_cols, 1, input_bytes)?;
    Ok(())
}

/// MODE.MULT holds a few words per input cell: the numbers, their sorted positions and
/// one run per distinct value. Its memory is linear in the input cells, and the cell
/// count is bounded by the work limit.
fn validate_mode_resources(cells: usize) -> Result<(), FormulaError> {
    if cells > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }
    let workspace = cells
        .checked_mul(size_of::<(u64, usize)>())
        .ok_or(FormulaError::Num)?;
    EvalMatrix::validate_shape(cells.div_euclid(2).max(1), 1, 1, workspace)?;
    Ok(())
}

fn validate_frequency_resources(data_cells: usize, bin_cells: usize) -> Result<(), FormulaError> {
    let comparisons = (bin_cells.max(1).ilog2() as usize + 1)
        .checked_mul(data_cells + bin_cells)
        .ok_or(FormulaError::Num)?;
    if comparisons > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }
    let output_rows = bin_cells.checked_add(1).ok_or(FormulaError::Num)?;
    let workspace = (data_cells + bin_cells * 2)
        .checked_mul(size_of::<f64>())
        .ok_or(FormulaError::Num)?;
    EvalMatrix::validate_shape(output_rows, 1, 1, workspace)?;
    Ok(())
}

struct Evaluation<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    depth: usize,
}
impl Evaluation<'_, '_> {
    fn matrix(&mut self, ast: &Ast) -> Result<EvalMatrix, FormulaError> {
        if let Some(matrix) =
            self.store
                .eval_dynamic_array(ast, self.sheet, self.pass, self.depth + 1)
        {
            return matrix;
        }
        let value = self
            .store
            .eval_ast(ast, self.sheet, self.pass, self.depth + 1);
        if let Value::Error(error) = value {
            return Err(error);
        }
        Ok(EvalMatrix::new(1, 1, vec![value]))
    }
    fn boolean(
        &mut self,
        arguments: &[Ast],
        index: usize,
        default: bool,
    ) -> Result<bool, FormulaError> {
        optional_ast(arguments, index).map_or(Ok(default), |ast| {
            bool_from_value(
                &self
                    .store
                    .eval_ast(ast, self.sheet, self.pass, self.depth + 1),
            )
        })
    }
}

pub(crate) fn evaluate_array(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let EvalAt { sheet, depth } = at;
    shape(store, function, arguments, sheet, pass)?;
    let mut evaluation = Evaluation {
        store,
        sheet,
        pass,
        depth,
    };
    if function == Function::FREQUENCY {
        return frequency(&mut evaluation, arguments);
    }
    if function == Function::MODE_MULT {
        return modes(&mut evaluation, arguments);
    }
    let y_matrix = evaluation.matrix(&arguments[0])?;
    let x_matrix = if let Some(ast) = optional_ast(arguments, 1) {
        evaluation.matrix(ast)?
    } else {
        EvalMatrix::new(
            y_matrix.rows,
            y_matrix.columns,
            (1..=y_matrix.values.len())
                .map(|index| Value::number(index as f64))
                .collect(),
        )
    };
    let is_vertical = y_matrix.columns == 1;
    let is_exponential = function == Function::LOGEST || function == Function::GROWTH;
    let is_prediction = function == Function::TREND || function == Function::GROWTH;
    let has_intercept = evaluation.boolean(arguments, if is_prediction { 3 } else { 2 }, true)?;
    if !is_prediction {
        let has_statistics = evaluation.boolean(arguments, 3, false)?;
        let options = FitOptions {
            is_vertical,
            has_intercept,
            is_exponential,
            has_statistics,
        };
        let fit = fit(&y_matrix, &x_matrix, options)?;
        let rows = if has_statistics { STATS_ROWS } else { 1 };
        return fit.statistics(rows, is_exponential);
    }
    let options = FitOptions {
        is_vertical,
        has_intercept,
        is_exponential,
        has_statistics: false,
    };
    let fit = fit(&y_matrix, &x_matrix, options)?;
    let predictions = if let Some(ast) = optional_ast(arguments, 2) {
        evaluation.matrix(ast)?
    } else {
        x_matrix
    };
    fit.predict(&predictions, options)
}

/// Regression inputs must be numbers: blank cells, text and logical values
/// give #VALUE!, as in Excel.
const fn strict_number(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Error(error) => Err(*error),
        Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
    }
}

fn numeric_values(matrix: &EvalMatrix) -> Result<Vec<f64>, FormulaError> {
    matrix
        .values
        .iter()
        .filter_map(|value| match value {
            Value::Number(number) => Some(Ok(*number)),
            Value::Error(error) => Some(Err(*error)),
            Value::Text(_) | Value::Bool(_) | Value::Blank => None,
        })
        .collect()
}

/// Each bin counts the values above the next smaller bin and at most the bin.
/// Results keep the order of `bins_array`; for equal bins, the first bin gets
/// the count. The last row counts the values above the largest bin.
fn frequency(
    evaluation: &mut Evaluation<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let numbers = numeric_values(&evaluation.matrix(&arguments[0])?)?;
    let bins = numeric_values(&evaluation.matrix(&arguments[1])?)?;
    let mut order = super::sorted_positions(bins.len(), &mut |left, right| {
        bins[left]
            .partial_cmp(&bins[right])
            .unwrap_or(Ordering::Equal)
    });
    // Equal bins always route to the first bin. Search only those distinct bins.
    order.dedup_by(|right, left| bins[*right] == bins[*left]);
    let sorted_bins: Vec<f64> = order.iter().map(|&index| bins[index]).collect();
    let mut counts = vec![0.0; bins.len() + 1];
    for number in numbers {
        let position = sorted_bins.partition_point(|&bin| bin < number);
        let slot = order.get(position).copied().unwrap_or(bins.len());
        counts[slot] += 1.0;
    }
    Ok(EvalMatrix::new(
        counts.len(),
        1,
        counts.into_iter().map(Value::number).collect(),
    ))
}

/// Returns every value that occurs most often, as one column, in the order of
/// first occurrence. No repeated value gives #N/A. Values typed directly as
/// arguments follow the scalar rules (TRUE and numeric text count); values
/// from references and arrays count only when they are numbers.
fn modes(
    evaluation: &mut Evaluation<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    let mut numbers = Vec::new();
    for argument in arguments {
        let names = evaluation.store.name_scope(evaluation.sheet);
        let from_range = is_reference(argument, names)
            || ast_produces_array(argument, evaluation.pass.shapes(names));
        let matrix = evaluation.matrix(argument)?;
        // An empty cell given alone is #VALUE!, as in MODE.SNGL (verified in
        // Excel 16.0.20625).
        if matches!(matrix.values.as_slice(), [Value::Blank]) {
            return Err(FormulaError::Value);
        }
        for value in &matrix.values {
            if let Some(number) = aggregate_number(value, from_range)? {
                // -0 and 0 are the same value.
                numbers.push(number + 0.0);
            }
        }
    }
    // The sort is stable, so each run of equal values starts at its first
    // occurrence.
    let positions = super::sorted_positions(numbers.len(), &mut |left, right| {
        numbers[left].total_cmp(&numbers[right])
    });
    let mut runs: Vec<(usize, usize)> = Vec::new(); // (first position, count)
    let mut highest = 0;
    for (index, &position) in positions.iter().enumerate() {
        let repeats = index > 0 && numbers[positions[index - 1]] == numbers[position];
        match runs.last_mut() {
            Some(run) if repeats => {
                run.1 += 1;
                highest = highest.max(run.1);
            }
            Some(_) | None => runs.push((position, 1)),
        }
    }
    if highest < 2 {
        return Err(FormulaError::Na);
    }
    // Mark the first occurrence of each mode, then read them in input order.
    let mut is_first_of_mode = vec![false; numbers.len()];
    for (first, count) in runs {
        is_first_of_mode[first] = count == highest;
    }
    let modes: Vec<Value> = numbers
        .iter()
        .zip(is_first_of_mode)
        .filter(|(_, is_mode)| *is_mode)
        .map(|(&number, _)| Value::number(number))
        .collect();
    Ok(EvalMatrix::new(modes.len(), 1, modes))
}

fn is_reference(ast: &Ast, names: NameScope<'_>) -> bool {
    match ast {
        Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::Structured(..) => true,
        Ast::LetSlot { expression, .. } => is_reference(expression, names),
        Ast::DefinedName(id, _) => {
            let read = names.read(*id);
            read.range().is_some()
                || read
                    .formula()
                    .is_some_and(|expression| is_reference(expression, names))
        }
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Parameter { .. }
        | Ast::Lambda(_)
        | Ast::RegexPattern(_)
        | Ast::Name(_)
        | Ast::UnresolvedStructured(_)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::LetName { .. }
        | Ast::Array { .. } => false,
    }
}

struct Fit {
    coefficients: Vec<f64>,
    intercept: f64,
    statistics: Option<FitStatistics>,
}

struct FitStatistics {
    errors: Vec<f64>,
    intercept_error: Value,
    residual_ss: f64,
    total_ss: f64,
    degrees: usize,
    rank: usize,
}

const fn predictor_count(
    y_rows: usize,
    y_cols: usize,
    x_rows: usize,
    x_cols: usize,
) -> Result<usize, FormulaError> {
    if y_rows == x_rows && y_cols == x_cols {
        return Ok(1);
    }
    if y_cols == 1 && y_rows == x_rows {
        return Ok(x_cols);
    }
    if y_rows == 1 && y_cols == x_cols {
        return Ok(x_rows);
    }
    Err(FormulaError::Ref)
}

/// Positions of predictor values in an x matrix. One predictor uses the cells
/// in order. Vertical data has one predictor per column, and horizontal data
/// has one predictor per row.
#[derive(Clone, Copy)]
struct PredictorLayout {
    predictors: usize,
    observations: usize,
    is_vertical: bool,
}

impl PredictorLayout {
    const fn index(self, observation: usize, predictor: usize) -> usize {
        if self.predictors == 1 {
            observation
        } else if self.is_vertical {
            observation * self.predictors + predictor
        } else {
            predictor * self.observations + observation
        }
    }
}

fn validate_fit_resources(observations: usize, predictors: usize) -> Result<(), FormulaError> {
    let work = observations
        .checked_mul(predictors)
        .and_then(|work| work.checked_mul(predictors + 1))
        .and_then(|work| work.checked_mul(QR_WORK_PER_CELL))
        .ok_or(FormulaError::Num)?;
    if work > SPILL_MAX_RECOMPUTE_CELLS {
        return Err(FormulaError::Num);
    }
    let workspace = observations
        .checked_mul(2 * predictors + 3)
        .and_then(|cells| cells.checked_add(2 * predictors * predictors))
        .and_then(|cells| cells.checked_mul(size_of::<f64>()))
        .ok_or(FormulaError::Num)?;
    EvalMatrix::validate_shape(observations, predictors, 2, workspace)?;
    Ok(())
}

/// How LINEST, LOGEST, TREND and GROWTH fit: which way the observations run,
/// whether the line has an intercept or the response is exponential, and
/// whether the statistics rows are wanted.
#[derive(Clone, Copy)]
struct FitOptions {
    is_vertical: bool,
    has_intercept: bool,
    is_exponential: bool,
    has_statistics: bool,
}

fn fit(
    y_matrix: &EvalMatrix,
    x_matrix: &EvalMatrix,
    options: FitOptions,
) -> Result<Fit, FormulaError> {
    let observation_count = y_matrix.values.len();
    let predictor_count = predictor_count(
        y_matrix.rows,
        y_matrix.columns,
        x_matrix.rows,
        x_matrix.columns,
    )?;
    validate_fit_resources(observation_count, predictor_count)?;
    let layout = PredictorLayout {
        predictors: predictor_count,
        observations: observation_count,
        is_vertical: options.is_vertical,
    };
    let mut data = CenteredData::read(y_matrix, x_matrix, &layout, options)?;
    let count = data.responses.len();
    let factor = QrFactor::of(&mut data.columns, options.has_statistics, count);
    let rank = factor.active.len();
    if count < rank + usize::from(options.has_intercept) {
        return Err(FormulaError::Num);
    }
    let coefficients = factor.coefficients(&data.responses, predictor_count);
    let intercept = data.response_mean - dot(&coefficients, &data.means);
    if !coefficients.iter().all(|number| number.is_finite()) || !intercept.is_finite() {
        return Err(FormulaError::Num);
    }
    // Predictions and coefficient-only results do not need residuals or errors.
    let statistics = options
        .has_statistics
        .then(|| data.statistics(&factor, &coefficients, options.has_intercept));
    Ok(Fit {
        coefficients,
        intercept,
        statistics,
    })
}

/// The regression data with each mean taken out: one column per predictor,
/// the responses (their logarithms for an exponential fit), and the means,
/// which are zero for a line through the origin.
struct CenteredData {
    columns: Vec<Vec<f64>>,
    means: Vec<f64>,
    responses: Vec<f64>,
    response_mean: f64,
}

impl CenteredData {
    /// Reads and centers the data; `#VALUE!` for a value that is not a
    /// number, and `#NUM!` for a response of an exponential fit that is not
    /// positive.
    fn read(
        y_matrix: &EvalMatrix,
        x_matrix: &EvalMatrix,
        layout: &PredictorLayout,
        options: FitOptions,
    ) -> Result<Self, FormulaError> {
        let mut responses = Vec::with_capacity(layout.observations);
        let mut columns = vec![Vec::with_capacity(layout.observations); layout.predictors];
        for (observation, y_value) in y_matrix.values.iter().enumerate() {
            let response = strict_number(y_value)?;
            if options.is_exponential && response <= 0.0 {
                return Err(FormulaError::Num);
            }
            responses.push(if options.is_exponential {
                response.ln()
            } else {
                response
            });
            for (predictor, column) in columns.iter_mut().enumerate() {
                let index = layout.index(observation, predictor);
                column.push(strict_number(&x_matrix.values[index])?);
            }
        }
        let count = responses.len() as f64;
        let mean_of = |values: &[f64]| {
            if options.has_intercept {
                values.iter().sum::<f64>() / count
            } else {
                0.0
            }
        };
        let response_mean = mean_of(&responses);
        let means: Vec<f64> = columns.iter().map(|column| mean_of(column)).collect();
        for (column, mean) in columns.iter_mut().zip(&means) {
            for number in column {
                *number -= mean;
            }
        }
        for response in &mut responses {
            *response -= response_mean;
        }
        Ok(Self {
            columns,
            means,
            responses,
            response_mean,
        })
    }

    /// LINEST's and LOGEST's statistics for the fitted `coefficients`.
    fn statistics(
        &self,
        factor: &QrFactor,
        coefficients: &[f64],
        has_intercept: bool,
    ) -> FitStatistics {
        let count = self.responses.len();
        let rank = factor.active.len();
        let total_ss = self
            .responses
            .iter()
            .map(|response| response * response)
            .sum();
        let residual_ss = (0..count)
            .map(|observation| {
                let residual = self.responses[observation]
                    - self
                        .columns
                        .iter()
                        .zip(coefficients)
                        .map(|(column, coefficient)| column[observation] * coefficient)
                        .sum::<f64>();
                residual * residual
            })
            .sum();
        let degrees = count - rank - usize::from(has_intercept);
        let variance = if degrees == 0 {
            0.0
        } else {
            residual_ss / degrees as f64
        };
        let inverse_columns = factor.inverse_columns();
        let mut errors = vec![0.0; coefficients.len()];
        for (row, &predictor) in factor.active.iter().enumerate() {
            let row_norm: f64 = inverse_columns
                .iter()
                .map(|inverse| inverse[row] * inverse[row])
                .sum();
            errors[predictor] = (variance * row_norm).sqrt();
        }
        let intercept_error = if has_intercept {
            let active_means: Vec<f64> = factor
                .active
                .iter()
                .map(|&predictor| self.means[predictor])
                .collect();
            let mean_variance: f64 = inverse_columns
                .iter()
                .map(|inverse| {
                    let projection = dot(&active_means, inverse);
                    projection * projection
                })
                .sum();
            Value::number((variance * (1.0 / count as f64 + mean_variance)).sqrt())
        } else {
            Value::Error(FormulaError::Na)
        };
        FitStatistics {
            errors,
            intercept_error,
            residual_ss,
            total_ss,
            degrees,
            rank,
        }
    }
}

/// A QR factor of the centered predictor columns that drops dependent
/// columns, whose coefficients and errors stay zero: the orthonormal basis
/// of the independent columns, the predictors they came from, and the upper
/// triangular factor R, indexed by basis row and predictor.
struct QrFactor {
    orthogonal: Vec<Vec<f64>>,
    active: Vec<usize>,
    triangular: Vec<Vec<f64>>,
}

impl QrFactor {
    /// Factors `columns` by Gram-Schmidt, orthogonalizing each column twice.
    /// `keep_columns` leaves them in place for the statistics; otherwise
    /// their buffers become the basis.
    fn of(columns: &mut [Vec<f64>], keep_columns: bool, count: usize) -> Self {
        let predictor_count = columns.len();
        let mut orthogonal: Vec<Vec<f64>> = Vec::new();
        let mut active = Vec::new();
        let mut triangular = vec![vec![0.0; predictor_count]; predictor_count];
        for (predictor, column) in columns.iter_mut().enumerate() {
            let original_norm = dot(column, column).sqrt();
            let mut residual = if keep_columns {
                column.clone()
            } else {
                std::mem::take(column)
            };
            for _ in 0..2 {
                project_out(&mut residual, &orthogonal, &mut triangular, predictor);
            }
            let norm = dot(&residual, &residual).sqrt();
            if norm <= original_norm * f64::EPSILON * count as f64 * QR_DEPENDENCE_FACTOR
                || norm == 0.0
            {
                continue;
            }
            triangular[active.len()][predictor] = norm;
            for number in &mut residual {
                *number /= norm;
            }
            active.push(predictor);
            orthogonal.push(residual);
        }
        Self {
            orthogonal,
            active,
            triangular,
        }
    }

    /// The coefficients that fit the centered `responses`, by back
    /// substitution through R.
    fn coefficients(&self, responses: &[f64], predictor_count: usize) -> Vec<f64> {
        let rank = self.active.len();
        let mut coefficients = vec![0.0; predictor_count];
        for basis_index in (0..rank).rev() {
            let predictor = self.active[basis_index];
            let remainder: f64 = ((basis_index + 1)..rank)
                .map(|next| {
                    self.triangular[basis_index][self.active[next]]
                        * coefficients[self.active[next]]
                })
                .sum();
            coefficients[predictor] = (dot(&self.orthogonal[basis_index], responses) - remainder)
                / self.triangular[basis_index][predictor];
        }
        coefficients
    }

    /// The columns of R's inverse, for the standard errors.
    fn inverse_columns(&self) -> Vec<Vec<f64>> {
        let rank = self.active.len();
        let mut inverse_columns = vec![vec![0.0; rank]; rank];
        for (column, inverse) in inverse_columns.iter_mut().enumerate() {
            for row in (0..=column).rev() {
                let remainder: f64 = ((row + 1)..=column)
                    .map(|next| self.triangular[row][self.active[next]] * inverse[next])
                    .sum();
                let identity = f64::from(row == column);
                inverse[row] = (identity - remainder) / self.triangular[row][self.active[row]];
            }
        }
        inverse_columns
    }
}

/// Removes from `residual` its projection on each of the `orthogonal`
/// columns, adding each projection to row `basis` of column `predictor` of
/// `triangular`.
fn project_out(
    residual: &mut [f64],
    orthogonal: &[Vec<f64>],
    triangular: &mut [Vec<f64>],
    predictor: usize,
) {
    for (basis_index, basis) in orthogonal.iter().enumerate() {
        let projection = dot(residual, basis);
        triangular[basis_index][predictor] += projection;
        for (number, basis_value) in residual.iter_mut().zip(basis) {
            *number -= projection * basis_value;
        }
    }
}

fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter()
        .zip(right)
        .map(|(left_value, right_value)| left_value * right_value)
        .sum()
}

impl Fit {
    /// TREND's or GROWTH's values at the predictors in `predictions`, laid out
    /// like them; `#NUM!` when a value overflows.
    fn predict(
        &self,
        predictions: &EvalMatrix,
        options: FitOptions,
    ) -> Result<EvalMatrix, FormulaError> {
        let predictor_count = self.coefficients.len();
        let Extent { rows, columns } = prediction_shape(
            predictor_count,
            options.is_vertical,
            predictions.rows,
            predictions.columns,
        )?;
        let output_count = rows * columns;
        let layout = PredictorLayout {
            predictors: predictor_count,
            observations: output_count,
            is_vertical: options.is_vertical,
        };
        let mut values = Vec::with_capacity(output_count);
        for observation in 0..output_count {
            let mut prediction = self.intercept;
            for (predictor, coefficient) in self.coefficients.iter().enumerate() {
                let index = layout.index(observation, predictor);
                prediction += coefficient * strict_number(&predictions.values[index])?;
            }
            let result = if options.is_exponential {
                prediction.exp()
            } else {
                prediction
            };
            if !result.is_finite() {
                return Err(FormulaError::Num);
            }
            values.push(Value::number(result));
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }

    fn statistics(self, rows: usize, is_exponential: bool) -> Result<EvalMatrix, FormulaError> {
        let columns = self.coefficients.len() + 1;
        let mut values = vec![Value::Error(FormulaError::Na); rows * columns];
        for (index, stored) in self
            .coefficients
            .iter()
            .rev()
            .chain(std::iter::once(&self.intercept))
            .enumerate()
        {
            let coefficient = if is_exponential {
                stored.exp()
            } else {
                *stored
            };
            if !coefficient.is_finite() {
                return Err(FormulaError::Num);
            }
            values[index] = Value::number(coefficient);
        }
        if let Some(statistics) = self.statistics {
            for (index, error) in statistics.errors.iter().rev().enumerate() {
                values[columns + index] = Value::number(*error);
            }
            values[2 * columns - 1] = statistics.intercept_error;
            let explained = (statistics.total_ss - statistics.residual_ss).max(0.0);
            values[2 * columns] = if statistics.total_ss == 0.0 {
                Value::Error(FormulaError::DivZero)
            } else {
                Value::number(explained / statistics.total_ss)
            };
            values[2 * columns + 1] = if statistics.degrees == 0 {
                Value::Error(FormulaError::DivZero)
            } else {
                Value::number((statistics.residual_ss / statistics.degrees as f64).sqrt())
            };
            // A perfect fit's F statistic is #NUM! in Excel 16, not #DIV/0!.
            values[3 * columns] = if statistics.rank == 0 || statistics.degrees == 0 {
                Value::Error(FormulaError::DivZero)
            } else if statistics.residual_ss == 0.0 {
                Value::Error(FormulaError::Num)
            } else {
                Value::number(
                    explained
                        / statistics.rank as f64
                        / (statistics.residual_ss / statistics.degrees as f64),
                )
            };
            values[3 * columns + 1] = Value::number(statistics.degrees as f64);
            values[4 * columns] = Value::number(explained);
            values[4 * columns + 1] = Value::number(statistics.residual_ss);
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }
}
