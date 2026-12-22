//! FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.SEASONALITY and
//! FORECAST.ETS.STAT: Excel's additive exponential-smoothing forecasts.
//!
//! Microsoft documents the arguments of these functions but not the
//! algorithm. The experiments behind each rule are on issue #384. Known gaps:
//! - FORECAST.ETS.CONFINT at a confidence of 85% or less can differ in the
//!   last digits, because Excel's normal quantile uses its own algorithm;
//! - a target 2,147,483,647.5 steps out differs from the tenth digit on;
//! - a timeline with points off the step grid.

mod calendar_units;
mod date_order;
mod detection;
mod model;
mod series;
mod usual_gap;

#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod verified_tests;

use self::model::Fit;
use self::series::{Aggregation, Completion, Series};
use super::super::functions::{require_arity, FuncAccumulator, FuncValue};
use super::super::lift::ValueArgs;
use super::arguments::number_arg;
use crate::convert::{excel_integer, f64_from_usize};
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(non_camel_case_types, reason = "variants spell the Excel names, with `_` for `.`")]
    FORECAST_ETS = "FORECAST.ETS",
    FORECAST_ETS_CONFINT = "FORECAST.ETS.CONFINT",
    FORECAST_ETS_SEASONALITY = "FORECAST.ETS.SEASONALITY",
    FORECAST_ETS_STAT = "FORECAST.ETS.STAT",
}

/// The arguments that take one value: the target, the confidence level,
/// the statistic and the seasonality, completion and aggregation codes.
/// The values and timeline are ranges or arrays.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::FORECAST_ETS => ValueArgs::at(&[0, 3, 4, 5]),
        Function::FORECAST_ETS_CONFINT => ValueArgs::at(&[0, 3, 4, 5, 6]),
        Function::FORECAST_ETS_SEASONALITY => ValueArgs::at(&[2, 3]),
        Function::FORECAST_ETS_STAT => ValueArgs::at(&[2, 3, 4, 5]),
    }
}

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    calculate(function, values).map_or_else(Value::Error, Value::number)
}

/// The confidence level CONFINT uses when none is given.
const DEFAULT_LEVEL: f64 = 0.95;
/// The seasonality code that asks for detection, the default.
const DETECT_SEASONS: usize = 1;

/// The whole numbers a code argument takes, and its default.
#[derive(Clone, Copy, Debug)]
struct Codes {
    default: Option<f64>,
    lowest: f64,
    highest: f64,
}

/// Seasonality: 1 detects, 0 is none; at most the hours of a leap year.
const SEASONALITY_CODES: Codes = Codes {
    default: Some(1.0),
    lowest: 0.0,
    highest: 8784.0,
};
const COMPLETION_CODES: Codes = Codes {
    default: Some(1.0),
    lowest: 0.0,
    highest: 1.0,
};
const AGGREGATION_CODES: Codes = Codes {
    default: Some(1.0),
    lowest: 1.0,
    highest: 7.0,
};
const STATISTIC_CODES: Codes = Codes {
    default: None,
    lowest: 1.0,
    highest: 8.0,
};
/// FORECAST.ETS takes horizons below 2^31 steps; CONFINT needs the step
/// above the horizon below it too.
const HORIZON_LIMIT: f64 = 2_147_483_648.0;
/// The statistics FORECAST.ETS.STAT shows, by code.
const ALPHA: usize = 1;
const BETA: usize = 2;
const GAMMA: usize = 3;
const MASE: usize = 4;
const SMAPE: usize = 5;
const MAE: usize = 6;
const RMSE: usize = 7;
const STEP: usize = 8;

/// The seasonality argument: detect it, or this season length, 0 for none.
#[derive(Clone, Copy, Debug)]
enum Seasons {
    Detect,
    Length(usize),
}

/// The optional arguments after the timeline.
#[derive(Clone, Copy, Debug)]
struct Options {
    seasons: Seasons,
    data: DataOptions,
}

/// How missing steps are filled and points on one date combined.
#[derive(Clone, Copy, Debug)]
struct DataOptions {
    completion: Completion,
    aggregation: Aggregation,
}

#[derive(Debug)]
struct Fitted {
    series: Series,
    fit: Fit,
}

/// Excel reads every argument of one value first, then compares the sizes of
/// the values and the timeline, and only then looks at the options' ranges.
/// Errors in cells of the values or the timeline come after all of that.
fn check_arguments(function: Function, values: &FuncAccumulator) -> FormulaResult<()> {
    let (data, least, most) = match function {
        Function::FORECAST_ETS => (1, 3, 6),
        Function::FORECAST_ETS_CONFINT => (1, 3, 7),
        Function::FORECAST_ETS_SEASONALITY => (0, 2, 4),
        Function::FORECAST_ETS_STAT => (0, 3, 6),
    };

    require_arity(values, least, most)?;

    let single = value_args(function);
    for index in 0..values.arg_count() {
        if single.takes(index) {
            number_arg(values, index, Some(0.0))?;
            continue;
        }

        if let Some(
            [FuncValue {
                value: Value::Error(error),
                from_range: false,
            }],
        ) = values.arg(index)
        {
            return Err(*error);
        }
    }

    let size = |index: usize| values.arg(index).unwrap_or_default().len();
    if size(data) != size(data + 1) {
        return Err(FormulaError::Na);
    }

    Ok(())
}

fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    check_arguments(function, values)?;

    match function {
        Function::FORECAST_ETS => {
            let target = number_arg(values, 0, None)?;
            let options = read_options(values, 3)?;
            let Fitted { series, fit } = fitted(values, 1, options)?;
            let horizon = series.horizon(target)?;
            if horizon >= HORIZON_LIMIT {
                return Err(FormulaError::Num);
            }
            Ok(fit.forecast(horizon))
        }
        Function::FORECAST_ETS_CONFINT => {
            let target = number_arg(values, 0, None)?;
            let level = number_arg(values, 3, Some(DEFAULT_LEVEL))?;
            if !(0.0..1.0).contains(&level) {
                return Err(FormulaError::Num);
            }
            let options = read_options(values, 4)?;
            let Fitted { series, fit } = fitted(values, 1, options)?;
            let horizon = series.horizon(target)?;
            if horizon <= 0.0 || horizon > HORIZON_LIMIT - 1.0 {
                return Err(FormulaError::Num);
            }
            fit.interval(&series.values, horizon, level)
        }
        Function::FORECAST_ETS_SEASONALITY => {
            let data = read_data_options(values, 2)?;
            let series = read_series(values, 0, data)?;
            Ok(f64_from_usize(detection::seasonality(&series.values)))
        }
        Function::FORECAST_ETS_STAT => {
            let statistic = whole_number(values, 2, STATISTIC_CODES)?;
            let options = read_options(values, 3)?;
            if statistic == STEP {
                return Ok(read_series(values, 0, options.data)?.step);
            }
            let Fitted { series, fit } = fitted(values, 0, options)?;
            Ok(shown_statistic(&fit, &series.values, statistic))
        }
    }
}

/// Statistic `code`, 1 to 7, of `fit` over `series`.
fn shown_statistic(fit: &Fit, series: &[f64], code: usize) -> f64 {
    let weights = fit.shown_weights();
    match code {
        ALPHA => weights.level,
        BETA => weights.trend,
        GAMMA => weights.season,
        MASE | SMAPE | MAE | RMSE => {
            let accuracy = fit.accuracy(series);
            match code {
                MASE => accuracy.mase,
                SMAPE => accuracy.smape,
                MAE => accuracy.mae,
                _ => accuracy.rmse,
            }
        }
        _ => f64::NAN,
    }
}

/// The series in the values and timeline arguments at `data` and
/// `data + 1`, and the model fitted to it.
fn fitted(values: &FuncAccumulator, data: usize, options: Options) -> FormulaResult<Fitted> {
    let series = read_series(values, data, options.data)?;
    let period = match options.seasons {
        Seasons::Detect => detection::seasonality(&series.values),
        Seasons::Length(length) => length,
    };
    let fit = Fit::new(&series.values, period);
    Ok(Fitted { series, fit })
}

fn read_series(
    values: &FuncAccumulator,
    data: usize,
    options: DataOptions,
) -> FormulaResult<Series> {
    Series::read(
        values.arg(data).unwrap_or_default(),
        values.arg(data + 1).unwrap_or_default(),
        options.completion,
        options.aggregation,
    )
}

/// The seasonality, completion and aggregation arguments from `first`.
fn read_options(values: &FuncAccumulator, first: usize) -> FormulaResult<Options> {
    let length = whole_number(values, first, SEASONALITY_CODES)?;
    let seasons = if length == DETECT_SEASONS {
        Seasons::Detect
    } else {
        Seasons::Length(length)
    };
    Ok(Options {
        seasons,
        data: read_data_options(values, first + 1)?,
    })
}

/// The completion and aggregation arguments from `first`.
fn read_data_options(values: &FuncAccumulator, first: usize) -> FormulaResult<DataOptions> {
    let completion = match whole_number(values, first, COMPLETION_CODES)? {
        0 => Completion::Zeros,
        _ => Completion::Interpolate,
    };
    let aggregation = match whole_number(values, first + 1, AGGREGATION_CODES)? {
        1 => Aggregation::Average,
        2 => Aggregation::Count,
        3 => Aggregation::CountA,
        4 => Aggregation::Max,
        5 => Aggregation::Median,
        6 => Aggregation::Min,
        _ => Aggregation::Sum,
    };
    Ok(DataOptions {
        completion,
        aggregation,
    })
}

/// The code argument at `index`; a fraction or a number outside the codes
/// is `#NUM!`, as Excel does not truncate these codes.
fn whole_number(values: &FuncAccumulator, index: usize, codes: Codes) -> FormulaResult<usize> {
    let number = number_arg(values, index, codes.default)?;
    if number.fract() != 0.0 || number < codes.lowest || number > codes.highest {
        return Err(FormulaError::Num);
    }
    let whole = excel_integer(number)?;
    usize::try_from(whole).map_err(|_negative| FormulaError::Num)
}
