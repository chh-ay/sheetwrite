use crate::convert::{excel_integer, f64_from_usize};
use crate::formula::Func;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::Value;
use crate::value::types::MAX_FUNCTION_ARGS;
use crate::value::types::RANGE_CELL_LIMIT;

use super::criteria::Criterion;
use super::functions::{require_arity, FuncAccumulator};
use super::near_zero;
use super::paired_sums::{check_lone_value, PairedSums};
use super::statistic_args::StatisticArgs;
use super::value::{aggregate_number, number_from_value};

pub(super) const MAX_SELECTION_VALUES: usize = RANGE_CELL_LIMIT as usize;
const MAX_CRITERIA_PAIRS: usize = 126;

#[derive(Clone, Copy)]
pub(super) enum NumberStatistic {
    Median,
    Mode,
    Large,
    Small,
    Rank,
    Percentile,
    Quartile,
    Variance(Spread),
    GeoMean,
    Paired(PairedKind),
}

/// VAR and STDEV over a sample (divided by n − 1) or a whole population (divided by n).
#[derive(Clone, Copy)]
pub(super) enum Spread {
    SampleVariance,
    PopulationVariance,
    SampleDeviation,
    PopulationDeviation,
}

impl Spread {
    const fn is_sample(self) -> bool {
        matches!(self, Self::SampleVariance | Self::SampleDeviation)
    }

    const fn is_deviation(self) -> bool {
        matches!(self, Self::SampleDeviation | Self::PopulationDeviation)
    }
}

impl NumberStatistic {
    pub(super) const fn is_paired(self) -> bool {
        matches!(self, Self::Paired(_))
    }

    /// Returns the sorted numbers when the pass shares the range.
    pub(super) const fn ordered_arg(self) -> Option<usize> {
        match self {
            Self::Large | Self::Small => Some(0),
            Self::Rank => Some(1),
            Self::Median
            | Self::Mode
            | Self::Percentile
            | Self::Quartile
            | Self::Variance(_)
            | Self::GeoMean
            | Self::Paired(_) => None,
        }
    }
}

enum Statistic {
    Numbers(NumberStatistic),
    ConditionalExtreme { maximum: bool },
    CountedAverage,
    CountedExtreme { maximum: bool },
    CountedVariance(Spread),
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
)]
const fn statistic(func: Func) -> Option<Statistic> {
    Some(match func {
        Func::Median => Statistic::Numbers(NumberStatistic::Median),
        Func::ModeSngl => Statistic::Numbers(NumberStatistic::Mode),
        Func::Large => Statistic::Numbers(NumberStatistic::Large),
        Func::Small => Statistic::Numbers(NumberStatistic::Small),
        Func::RankEq => Statistic::Numbers(NumberStatistic::Rank),
        Func::PercentileInc => Statistic::Numbers(NumberStatistic::Percentile),
        Func::QuartileInc => Statistic::Numbers(NumberStatistic::Quartile),
        Func::StdevS => Statistic::Numbers(NumberStatistic::Variance(Spread::SampleDeviation)),
        Func::StdevP => Statistic::Numbers(NumberStatistic::Variance(Spread::PopulationDeviation)),
        Func::VarS => Statistic::Numbers(NumberStatistic::Variance(Spread::SampleVariance)),
        Func::VarP => Statistic::Numbers(NumberStatistic::Variance(Spread::PopulationVariance)),
        Func::GeoMean => Statistic::Numbers(NumberStatistic::GeoMean),
        Func::Correl => Statistic::Numbers(NumberStatistic::Paired(PairedKind::Correlation)),
        Func::CovarianceS => {
            Statistic::Numbers(NumberStatistic::Paired(PairedKind::SampleCovariance))
        }
        Func::CovarianceP => {
            Statistic::Numbers(NumberStatistic::Paired(PairedKind::PopulationCovariance))
        }
        Func::MaxIfs => Statistic::ConditionalExtreme { maximum: true },
        Func::MinIfs => Statistic::ConditionalExtreme { maximum: false },
        Func::AverageA => Statistic::CountedAverage,
        Func::MaxA => Statistic::CountedExtreme { maximum: true },
        Func::MinA => Statistic::CountedExtreme { maximum: false },
        Func::StdevA => Statistic::CountedVariance(Spread::SampleDeviation),
        Func::StdevPA => Statistic::CountedVariance(Spread::PopulationDeviation),
        Func::VarA => Statistic::CountedVariance(Spread::SampleVariance),
        Func::VarPA => Statistic::CountedVariance(Spread::PopulationVariance),
        _ => return None,
    })
}

pub(super) const fn number_statistic(func: Func) -> Option<NumberStatistic> {
    match statistic(func) {
        Some(Statistic::Numbers(statistic)) => Some(statistic),
        Some(
            Statistic::ConditionalExtreme { .. }
            | Statistic::CountedAverage
            | Statistic::CountedExtreme { .. }
            | Statistic::CountedVariance(_),
        )
        | None => None,
    }
}

pub(super) fn apply(func: Func, values: &FuncAccumulator) -> Option<EvalResult> {
    Some(match statistic(func)? {
        Statistic::Numbers(statistic) => apply_numbers(
            statistic,
            &mut StatisticArgs::from_accumulator(values, statistic),
        ),
        Statistic::ConditionalExtreme { maximum } => conditional_extreme(values, maximum),
        Statistic::CountedAverage => aggregate_result(counted_average(values)),
        Statistic::CountedExtreme { maximum } => aggregate_result(counted_extreme(values, maximum)),
        Statistic::CountedVariance(spread) => aggregate_result(counted_variance(values, spread)),
    })
}

pub(super) fn apply_numbers(statistic: NumberStatistic, values: &mut StatisticArgs) -> EvalResult {
    aggregate_result(match statistic {
        NumberStatistic::Median => median(values),
        NumberStatistic::Mode => mode_sngl(values),
        NumberStatistic::Large => large_small(values, false),
        NumberStatistic::Small => large_small(values, true),
        NumberStatistic::Rank => rank_eq(values),
        NumberStatistic::Percentile => percentile_inc(values),
        NumberStatistic::Quartile => quartile_inc(values),
        NumberStatistic::Variance(spread) => variance_result(values, spread),
        NumberStatistic::GeoMean => geomean(values),
        NumberStatistic::Paired(kind) => paired_result(values, kind),
    })
}

fn aggregate_result(result: Result<f64, FormulaError>) -> Value {
    result.map_or_else(Value::Error, Value::number)
}

fn require_args(
    values: &StatisticArgs,
    minimum: usize,
    maximum: usize,
) -> Result<(), FormulaError> {
    if (minimum..=maximum).contains(&values.arg_count()) {
        Ok(())
    } else {
        Err(FormulaError::Value)
    }
}

fn require_at_least_one_arg(values: &StatisticArgs) -> Result<(), FormulaError> {
    require_args(values, 1, MAX_FUNCTION_ARGS)
}

fn number_at(
    values: &StatisticArgs,
    index: usize,
    default: Option<f64>,
) -> Result<f64, FormulaError> {
    match values.arg_value(index) {
        Some(value) => number_from_value(value),
        None => default.ok_or(FormulaError::Value),
    }
}

/// The number is truncated toward zero.
fn integer_at(values: &StatisticArgs, index: usize) -> Result<i64, FormulaError> {
    let number = number_at(values, index, None)?;
    if !number.is_finite() || number < i64::MIN as f64 || number > i64::MAX as f64 {
        return Err(FormulaError::Num);
    }
    Ok(number.trunc() as i64)
}

fn median(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_at_least_one_arg(values)?;
    let numbers = values.all_numbers(MAX_SELECTION_VALUES)?;
    if numbers.is_empty() {
        return Err(FormulaError::Num);
    }
    let middle = numbers.len().div_euclid(2);
    let odd = middle * 2 != numbers.len();
    let (left, upper, _) = numbers.select_nth_unstable_by(middle, f64::total_cmp);
    if odd {
        return Ok(*upper);
    }
    let lower = left
        .iter()
        .copied()
        .max_by(f64::total_cmp)
        .ok_or(FormulaError::Num)?;
    Ok(lower * 0.5 + *upper * 0.5)
}

/// The value that occurs most often, and of several the one that comes first.
fn mode_sngl(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_at_least_one_arg(values)?;
    // An empty argument or an empty cell given alone is #VALUE!, while empty
    // cells inside a range are skipped: `MODE.SNGL(,2,2)`, and
    // `MODE.SNGL(A1,2,2)` of an empty A1 (verified in Excel 16.0.20625).
    if values.has_lone_empty_value() {
        return Err(FormulaError::Value);
    }
    let numbers = values.all_numbers(MAX_SELECTION_VALUES)?;
    if numbers.len() < 2 {
        return Err(FormulaError::Na);
    }

    let mut sorted = Vec::new();
    sorted.try_reserve_exact(numbers.len())?;
    sorted.extend_from_slice(numbers);
    crate::value::sorting::sort_f64(&mut sorted);

    let highest = sorted
        .chunk_by(|left, right| left == right)
        .map(<[f64]>::len)
        .max()
        .unwrap_or_default();
    if highest < 2 {
        return Err(FormulaError::Na);
    }

    numbers
        .iter()
        .find(|&&number| {
            let first = sorted.partition_point(|&other| other < number);
            sorted.get(first + highest - 1) == Some(&number)
        })
        .copied()
        .ok_or(FormulaError::Na)
}

/// The k of LARGE or SMALL. A fraction rounds toward the smaller value, so
/// LARGE takes the third largest for 2.5 and SMALL the second smallest.
fn selected_rank(k: f64, ascending: bool) -> Result<usize, FormulaError> {
    let limit = f64_from_usize(MAX_SELECTION_VALUES);
    if !(1.0..=limit).contains(&k) {
        return Err(FormulaError::Num);
    }
    let whole = excel_integer(if ascending { k.floor() } else { k.ceil() })?;
    Ok(usize::try_from(whole)?)
}

fn large_small(values: &mut StatisticArgs, ascending: bool) -> Result<f64, FormulaError> {
    require_args(values, 2, 2)?;
    values.numbers(0, MAX_SELECTION_VALUES)?;
    let k = selected_rank(number_at(values, 1, None)?, ascending)?;
    if let Some(sorted) = values.ordered() {
        if k > sorted.len() {
            return Err(FormulaError::Num);
        }
        let index = if ascending { k - 1 } else { sorted.len() - k };
        return sorted.get(index).copied().ok_or(FormulaError::Num);
    }
    let numbers = values.numbers(0, MAX_SELECTION_VALUES)?;
    if k > numbers.len() {
        return Err(FormulaError::Num);
    }
    let index = if ascending { k - 1 } else { numbers.len() - k };
    let (_, selected, _) = numbers.select_nth_unstable_by(index, f64::total_cmp);
    Ok(*selected)
}

fn rank_eq(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_args(values, 2, 3)?;
    let target = number_at(values, 0, None)?;
    if values.ordered().is_some() {
        values.numbers(1, MAX_SELECTION_VALUES)?;
        return sorted_rank(values, target);
    }
    let numbers = values.numbers(1, MAX_SELECTION_VALUES)?;
    if numbers.is_empty() || !numbers.contains(&target) {
        return Err(FormulaError::Na);
    }
    let ascending = number_at(values, 2, Some(0.0))? != 0.0;
    let before = values
        .numbers(1, MAX_SELECTION_VALUES)?
        .iter()
        .filter(|&&value| {
            if ascending {
                value < target
            } else {
                value > target
            }
        })
        .count();
    Ok((before + 1) as f64)
}

/// [`rank_eq`] by binary search in the sorted numbers of a shared range.
fn sorted_rank(values: &StatisticArgs, target: f64) -> Result<f64, FormulaError> {
    let sorted = values.ordered().unwrap_or_default();
    let below = sorted.partition_point(|&value| value < target);
    let through = sorted.partition_point(|&value| value <= target);
    if below == through {
        return Err(FormulaError::Na);
    }
    let ascending = number_at(values, 2, Some(0.0))? != 0.0;
    let before = if ascending {
        below
    } else {
        sorted.len() - through
    };
    Ok((before + 1) as f64)
}

fn percentile_inc(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_args(values, 2, 2)?;
    values.numbers(0, MAX_SELECTION_VALUES)?;
    let fraction = number_at(values, 1, None)?;
    percentile(values.numbers(0, MAX_SELECTION_VALUES)?, fraction)
}

fn quartile_inc(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_args(values, 2, 2)?;
    let quartile = integer_at(values, 1)?;
    if !(0..=4).contains(&quartile) {
        return Err(FormulaError::Num);
    }
    let numbers = values.numbers(0, MAX_SELECTION_VALUES)?;
    percentile(numbers, quartile as f64 * 0.25)
}

/// Reorders `numbers`. Conditional-format percentile thresholds read it too.
pub(crate) fn percentile(numbers: &mut [f64], fraction: f64) -> Result<f64, FormulaError> {
    if numbers.is_empty() || !(0.0..=1.0).contains(&fraction) {
        return Err(FormulaError::Num);
    }
    let rank = (numbers.len() - 1) as f64 * fraction;
    let lower_index = rank.floor() as usize;
    let interpolation = rank - lower_index as f64;
    let (_, lower_slot, right) = numbers.select_nth_unstable_by(lower_index, f64::total_cmp);
    if interpolation == 0.0 {
        return Ok(*lower_slot);
    }
    let lower = *lower_slot;
    let upper = right
        .iter()
        .copied()
        .min_by(f64::total_cmp)
        .ok_or(FormulaError::Num)?;
    Ok(lower * (1.0 - interpolation) + upper * interpolation)
}

#[derive(Default)]
struct Moments {
    count: usize,
    mean: f64,
    m2: f64,
}

impl Moments {
    fn push(&mut self, value: f64) -> Result<(), FormulaError> {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        self.m2 += delta * (value - self.mean);
        if self.mean.is_finite() && self.m2.is_finite() {
            Ok(())
        } else {
            Err(FormulaError::Num)
        }
    }
}

fn variance_result(values: &mut StatisticArgs, spread: Spread) -> Result<f64, FormulaError> {
    require_at_least_one_arg(values)?;
    variance(values.all_numbers(MAX_SELECTION_VALUES)?, spread)
}

fn variance(numbers: &[f64], spread: Spread) -> Result<f64, FormulaError> {
    let mut moments = Moments::default();
    for &value in numbers {
        moments.push(value)?;
    }
    let divisor = if spread.is_sample() {
        if moments.count < 2 {
            return Err(FormulaError::DivZero);
        }
        moments.count - 1
    } else {
        if moments.count == 0 {
            return Err(FormulaError::DivZero);
        }
        moments.count
    };
    let variance = (moments.m2 / divisor as f64).max(0.0);
    Ok(if spread.is_deviation() {
        variance.sqrt()
    } else {
        variance
    })
}

/// How a function reads the values of an array.
#[derive(Clone, Copy, Debug)]
pub(super) enum ArrayValues {
    LikeCells,
    /// COUNTA.
    AllCount,
    /// AVERAGEA: no logical values, and 0 for text.
    TextIsZero,
    /// MAXA, MINA, STDEVA, STDEVPA, VARA and VARPA: no text either.
    NumbersOnly,
}

impl ArrayValues {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function reads an array like cells"
    )]
    pub(super) const fn of(func: Func) -> Self {
        match func {
            Func::CountA => Self::AllCount,
            Func::AverageA => Self::TextIsZero,
            Func::MaxA | Func::MinA | Func::StdevA | Func::StdevPA | Func::VarA | Func::VarPA => {
                Self::NumbersOnly
            }
            _ => Self::LikeCells,
        }
    }

    /// `value` as the cell that counts the same; an empty cell doesn't count.
    pub(super) fn read(self, value: Value) -> Value {
        match (self, value) {
            (Self::AllCount, Value::Blank) | (Self::TextIsZero, Value::Text(_)) => {
                Value::number(0.0)
            }
            (Self::NumbersOnly, Value::Text(_))
            | (Self::TextIsZero | Self::NumbersOnly, Value::Bool(_)) => Value::Blank,
            (_, same) => same,
        }
    }
}

/// The values of AVERAGEA, MAXA, MINA, STDEVA, STDEVPA, VARA and VARPA. A
/// logical value counts as 1 or 0 and text in a reference as 0. Text typed
/// as an argument is read as a number. Empty cells are skipped.
fn counted_numbers(values: &FuncAccumulator) -> Result<Vec<f64>, FormulaError> {
    require_arity(values, 1, MAX_FUNCTION_ARGS)?;

    let entries = values.entries();

    if entries.len() > MAX_SELECTION_VALUES {
        return Err(FormulaError::Num);
    }

    let mut numbers = Vec::new();

    for entry in entries {
        let counted = match &entry.value {
            Value::Bool(value) => Some(if *value { 1.0 } else { 0.0 }),
            Value::Text(_) if entry.from_range => Some(0.0),
            value @ (Value::Number(_) | Value::Text(_) | Value::Blank | Value::Error(_)) => {
                aggregate_number(value, entry.from_range)?
            }
        };

        if let Some(number) = counted {
            numbers.push(number);
        }
    }

    Ok(numbers)
}

fn counted_average(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    let numbers = counted_numbers(values)?;

    let last = *numbers.last().ok_or(FormulaError::DivZero)?;
    let sum = near_zero::total(numbers.iter().sum(), last);

    Ok(sum / numbers.len() as f64)
}

fn counted_extreme(values: &FuncAccumulator, is_maximum: bool) -> Result<f64, FormulaError> {
    let numbers = counted_numbers(values)?;
    let extreme = if is_maximum {
        numbers.iter().copied().reduce(f64::max)
    } else {
        numbers.iter().copied().reduce(f64::min)
    };

    Ok(extreme.unwrap_or_default())
}

fn counted_variance(values: &FuncAccumulator, spread: Spread) -> Result<f64, FormulaError> {
    variance(&counted_numbers(values)?, spread)
}

fn geomean(values: &mut StatisticArgs) -> Result<f64, FormulaError> {
    require_at_least_one_arg(values)?;
    let numbers = values.all_numbers(MAX_SELECTION_VALUES)?;
    if numbers.is_empty() || numbers.iter().any(|&value| value <= 0.0) {
        return Err(FormulaError::Num);
    }
    let mut sum = 0.0;
    let mut correction = 0.0;
    for value in numbers.iter().copied() {
        let logarithm = value.ln();
        let adjusted = logarithm - correction;
        let next = sum + adjusted;
        correction = (next - sum) - adjusted;
        sum = next;
    }
    let result = (sum / numbers.len() as f64).exp();
    if result.is_finite() {
        Ok(result)
    } else {
        Err(FormulaError::Num)
    }
}

#[derive(Clone, Copy)]
pub(super) enum PairedKind {
    Correlation,
    SampleCovariance,
    PopulationCovariance,
}

impl PairedKind {
    pub(super) fn result(self, sums: &PairedSums) -> Result<f64, FormulaError> {
        match self {
            Self::Correlation => sums.correlation(),
            Self::SampleCovariance if sums.count < 2.0 => Err(FormulaError::DivZero),
            Self::SampleCovariance => Ok(sums.sxy / (sums.count - 1.0)),
            Self::PopulationCovariance => Ok(sums.sxy / sums.count),
        }
    }
}

fn paired_result(values: &StatisticArgs, kind: PairedKind) -> Result<f64, FormulaError> {
    require_args(values, 2, 2)?;
    for index in 0..2 {
        values.lone_value(index).map_or(Ok(()), check_lone_value)?;
    }

    let sums = PairedSums::of(
        values.paired(0).iter().copied(),
        values.paired(1).iter().copied(),
    )?;
    kind.result(&sums)
}

fn conditional_extreme(values: &FuncAccumulator, maximum: bool) -> Value {
    let arg_count = values.arg_count();
    if arg_count < 3
        || arg_count.is_multiple_of(2)
        || (arg_count - 1).div_euclid(2) > MAX_CRITERIA_PAIRS
    {
        return Value::Error(FormulaError::Value);
    }
    let target = values.arg(0).unwrap_or_default();
    let target_shape = values.arg_shape(0);
    let mut criteria = Vec::new();
    if criteria.try_reserve((arg_count - 1).div_euclid(2)).is_err() {
        return Value::Error(FormulaError::Num);
    }
    for pair in (1..arg_count).step_by(2) {
        let range = values.arg(pair).unwrap_or_default();
        if values.arg_shape(pair) != target_shape {
            return Value::Error(FormulaError::Value);
        }
        let Some(criterion_value) = values.arg_value(pair + 1) else {
            return Value::Error(FormulaError::Value);
        };
        match Criterion::parse_argument(criterion_value.clone()) {
            Ok(criterion) => criteria.push((range, criterion)),
            Err(error) => return Value::Error(error),
        }
    }

    let mut result: Option<f64> = None;
    for (index, entry) in target.iter().enumerate() {
        if !criteria
            .iter()
            .all(|(range, criterion)| criterion.matches(&range[index].value))
        {
            continue;
        }
        match entry.value {
            Value::Number(value) if value.is_finite() => {
                result = Some(match result {
                    Some(current) if maximum => current.max(value),
                    Some(current) => current.min(value),
                    None => value,
                });
            }
            Value::Number(_) => return Value::Error(FormulaError::Num),
            Value::Error(error) => return Value::Error(error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => {}
        }
    }
    Value::number(result.unwrap_or_default())
}
