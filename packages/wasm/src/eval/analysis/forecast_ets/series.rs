//! The evenly spaced series FORECAST.ETS fits, read from its values and
//! timeline: pairs whose timeline or value is not a number are dropped,
//! points on one date are aggregated, the step is the most common gap, and
//! missing steps are filled. Inferred from Excel's results (see the
//! family's documentation).

use super::super::sorted_positions;
use crate::convert::{div_floor, excel_integer, f64_from_usize, rem_floor};
use crate::eval::date::{date_parts, date_serial};
use crate::eval::functions::FuncValue;
use crate::sorting::sort_f64;
use crate::types::{FormulaError, FormulaResult, Value};

/// How FORECAST.ETS fills a step of the timeline with no point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Completion {
    /// Zero, data completion 0.
    Zeros,
    /// The line between the neighboring points, data completion 1.
    Interpolate,
}

/// How FORECAST.ETS combines points that share a timeline value: the
/// aggregation codes 1 to 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Aggregation {
    Average,
    Count,
    CountA,
    Max,
    Median,
    Min,
    Sum,
}

/// The share of the steps that may be missing; more is `#NUM!`.
const MISSING_SHARE: f64 = 0.3;
/// The slack on that share, for the rounding of its product.
const MISSING_SLACK: f64 = 1e-9;
/// Timeline gaps are compared rounded to this many decimal places.
const GAP_DECIMALS: f64 = 1e10;
/// A target at or before this many steps before the first point is `#NUM!`.
const EARLIEST_POSITION: f64 = -0.999;
/// A horizon this close to a whole number of steps is that number: on the
/// timeline 0.1, 0.2, …, 1.3, Excel puts 1.4 exactly one step on, though
/// the subtraction leaves 0.9999999999999987.
const WHOLE_STEP_SLACK: f64 = 1e-9;
/// The fewest and most days a month apart, and the share of the shortest
/// gap the month step allows, by which dates count as monthly.
const SHORTEST_MONTH_DAYS: f64 = 27.0;
const LONGEST_MONTH_DAYS: f64 = 31.5;
const SHORTEST_GAP_SHARE: f64 = 0.9;
const MONTHS_PER_YEAR: i64 = 12;

/// An evenly spaced series and where its timeline puts it.
#[derive(Debug)]
pub(super) struct Series {
    /// The value at each step, missing steps filled.
    pub(super) values: Vec<f64>,
    /// The most common gap between timeline values, which
    /// FORECAST.ETS.STAT shows as statistic 8.
    pub(super) step: f64,
    first: f64,
    last: f64,
    /// The months per step when the timeline is dates a month or more
    /// apart, so steps follow the calendar.
    months: Option<i64>,
}

/// Timeline values and the values beside them: the kept pairs in their
/// order, then the distinct timeline values with their aggregates.
struct Points {
    times: Vec<f64>,
    /// The value, or NaN for a text or logical value COUNTA counts.
    values: Vec<f64>,
}

impl Series {
    /// Reads `values` against `timeline`, which must be the same size.
    pub(super) fn read(
        values: &[FuncValue],
        timeline: &[FuncValue],
        completion: Completion,
        aggregation: Aggregation,
    ) -> FormulaResult<Self> {
        if values.len() != timeline.len() {
            return Err(FormulaError::Na);
        }
        let pairs = kept_pairs(values, timeline, aggregation)?;
        if pairs.times.len() < 2 {
            return Err(FormulaError::DivZero);
        }
        let points = aggregate_points(&pairs, aggregation);
        let times = &points.times;
        let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
            return Err(FormulaError::Num);
        };
        if times.len() < 2 {
            return Err(FormulaError::Num);
        }
        let gaps: Vec<f64> = times
            .windows(2)
            .map(|pair| match pair {
                [earlier, later] => ((later - earlier) * GAP_DECIMALS).round() / GAP_DECIMALS,
                _ => 0.0,
            })
            .collect();
        let step = most_common(&gaps);
        let month_steps = monthly_step(times, &gaps);
        let positions = match &month_steps {
            Some(steps) => month_positions(steps)?,
            None => step_positions(times, first, step)?,
        };
        let values = filled_grid(&positions, &points.values, completion)?;
        Ok(Self {
            values,
            step,
            first,
            last,
            months: month_steps.map(|steps| steps.months),
        })
    }

    /// The steps from the last point to `target`, fractional between
    /// steps; `#NUM!` for a target at or before 0.999 steps before the
    /// first point.
    pub(super) fn horizon(&self, target: f64) -> FormulaResult<f64> {
        let (horizon, position) = match self.months {
            Some(months) => {
                let horizon = self.month_horizon(target, months)?;
                (horizon, horizon + f64_from_usize(self.values.len()) - 1.0)
            }
            None => (
                (target - self.last) / self.step,
                (target - self.first) / self.step,
            ),
        };
        if position <= EARLIEST_POSITION || !horizon.is_finite() {
            return Err(FormulaError::Num);
        }
        let whole = horizon.round();
        Ok(if (horizon - whole).abs() <= WHOLE_STEP_SLACK {
            whole
        } else {
            horizon
        })
    }

    /// The steps from the last date to `target` when steps are `months`
    /// calendar months: whole steps land on the last date's day of the
    /// month, as DATE carries an overflowing day, and the days between
    /// them are shared evenly.
    fn month_horizon(&self, target: f64, months: i64) -> FormulaResult<f64> {
        let last = date_parts(self.last).ok_or(FormulaError::Num)?;
        let wanted = month_number(target).ok_or(FormulaError::Num)?;
        let landing = |steps: i64| -> FormulaResult<f64> {
            let month = steps
                .checked_mul(months)
                .and_then(|offset| offset.checked_add(last.month))
                .ok_or(FormulaError::Num)?;
            date_serial(last.year, month, last.day)
        };
        let month_gap = wanted - (last.year * MONTHS_PER_YEAR + last.month - 1);
        let mut steps = month_gap.div_euclid(months);
        let mut below = landing(steps)?;
        let mut above = landing(steps + 1)?;
        loop {
            if above <= target {
                steps += 1;
                below = above;
                above = landing(steps + 1)?;
            } else if below > target {
                steps -= 1;
                above = below;
                below = landing(steps)?;
            } else {
                break;
            }
        }
        Ok(steps_as_number(steps)? + (target - below) / (above - below))
    }
}

/// A whole number of steps as a double.
fn steps_as_number(steps: i64) -> FormulaResult<f64> {
    let narrow = i32::try_from(steps).map_err(|_too_many| FormulaError::Num)?;
    Ok(f64::from(narrow))
}

/// The pairs whose timeline value is a number and whose value is a number,
/// or for COUNTA any value but a blank. The first error in either stops.
fn kept_pairs(
    values: &[FuncValue],
    timeline: &[FuncValue],
    aggregation: Aggregation,
) -> FormulaResult<Points> {
    let mut pairs = Points {
        times: Vec::with_capacity(values.len()),
        values: Vec::with_capacity(values.len()),
    };
    for (value, time_cell) in values.iter().zip(timeline) {
        if let Value::Error(error) = value.value {
            return Err(error);
        }
        let time = match time_cell.value {
            Value::Error(error) => return Err(error),
            Value::Number(number) if number.is_finite() => number,
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank => continue,
        };
        let kept = match value.value {
            Value::Number(number) if number.is_finite() => number,
            Value::Text(_) | Value::Bool(_) if aggregation == Aggregation::CountA => f64::NAN,
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
                continue
            }
        };
        pairs.times.push(time);
        pairs.values.push(kept);
    }
    Ok(pairs)
}

/// The distinct timeline values in ascending order, and each one's
/// aggregated value.
fn aggregate_points(pairs: &Points, aggregation: Aggregation) -> Points {
    let order = sorted_positions(pairs.times.len(), &mut |left, right| {
        pairs.times[left].total_cmp(&pairs.times[right])
    });
    let mut points = Points {
        times: Vec::new(),
        values: Vec::new(),
    };
    let mut group = Vec::new();
    let mut start = 0;
    while start < order.len() {
        let time = pairs.times[order[start]];
        group.clear();
        let mut end = start;
        while end < order.len() && pairs.times[order[end]] == time {
            group.push(pairs.values[order[end]]);
            end += 1;
        }
        points.times.push(time);
        points.values.push(aggregate(&mut group, aggregation));
        start = end;
    }
    points
}

/// The aggregate of one date's values, in the order they appear.
fn aggregate(group: &mut [f64], aggregation: Aggregation) -> f64 {
    let count = f64_from_usize(group.len());
    match aggregation {
        Aggregation::Average => total(group) / count,
        Aggregation::Count | Aggregation::CountA => count,
        Aggregation::Max => group.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        Aggregation::Min => group.iter().copied().fold(f64::INFINITY, f64::min),
        Aggregation::Sum => total(group),
        Aggregation::Median => {
            sort_f64(group);
            let middle = div_floor(group.len(), 2);
            match (group.get(middle.wrapping_sub(1)), group.get(middle)) {
                (Some(below), Some(above)) if rem_floor(group.len(), 2) == 0 => {
                    (below + above) / 2.0
                }
                (_, Some(center)) => *center,
                _ => f64::NAN,
            }
        }
    }
}

/// The sum of `values`, added in order.
fn total(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |sum, value| sum + value)
}

/// A gap value, how often it occurs, and where it first appears.
#[derive(Clone, Copy, Debug)]
struct GapCount {
    count: usize,
    first: usize,
    gap: f64,
}

/// The most common of `gaps`; of equally common ones, the first to appear.
fn most_common(gaps: &[f64]) -> f64 {
    let order = sorted_positions(gaps.len(), &mut |left, right| {
        gaps[left].total_cmp(&gaps[right])
    });
    let mut best = GapCount {
        count: 0,
        first: usize::MAX,
        gap: f64::NAN,
    };
    let mut start = 0;
    while start < order.len() {
        let gap = gaps[order[start]];
        let mut end = start;
        while end < order.len() && gaps[order[end]] == gap {
            end += 1;
        }
        let count = end - start;
        let first = order[start];
        if count > best.count || (count == best.count && first < best.first) {
            best = GapCount { count, first, gap };
        }
        start = end;
    }
    best.gap
}

/// The months since year 0 of the date at `serial`, from the year and month
/// DATE would give it.
#[inline(never)]
fn month_number(serial: f64) -> Option<i64> {
    let parts = date_parts(serial)?;
    Some(parts.year * MONTHS_PER_YEAR + parts.month - 1)
}

/// Dates a whole number of calendar months apart.
struct MonthSteps {
    /// The months per step.
    months: i64,
    /// Each date's [`month_number`].
    numbers: Vec<i64>,
}

/// The months per step when the timeline is whole positive serials whose
/// gaps all run 27 to 31.5 days per calendar month; `None` otherwise.
fn monthly_step(times: &[f64], gaps: &[f64]) -> Option<MonthSteps> {
    let mut numbers = Vec::with_capacity(times.len());
    for &time in times {
        if time.fract() != 0.0 || time <= 0.0 {
            return None;
        }
        numbers.push(month_number(time)?);
    }
    let month_gaps: Vec<f64> = numbers
        .windows(2)
        .map(|pair| match pair {
            [earlier, later] => steps_as_number(later - earlier).unwrap_or(0.0),
            _ => 0.0,
        })
        .collect();
    let months = most_common(&month_gaps);
    if months < 1.0 {
        return None;
    }
    let shortest = gaps.iter().copied().fold(f64::INFINITY, f64::min);
    let monthly = gaps.iter().zip(&month_gaps).all(|(&days, &apart)| {
        apart <= 0.0 || (SHORTEST_MONTH_DAYS..=LONGEST_MONTH_DAYS).contains(&(days / apart))
    });
    let long_enough = shortest >= SHORTEST_MONTH_DAYS * months * SHORTEST_GAP_SHARE;
    (monthly && long_enough).then(|| MonthSteps {
        months: excel_integer(months).unwrap_or(1),
        numbers,
    })
}

/// Each date's step from the first when steps are calendar months.
fn month_positions(steps: &MonthSteps) -> FormulaResult<Vec<usize>> {
    let first = steps.numbers.first().copied().unwrap_or(0);
    let mut positions = Vec::with_capacity(steps.numbers.len());
    for number in &steps.numbers {
        let offset = (number - first).div_euclid(steps.months);
        positions.push(usize::try_from(offset).map_err(|_before_first| FormulaError::Num)?);
    }
    Ok(positions)
}

/// Each timeline value's step from the first, rounded to the nearest step.
fn step_positions(times: &[f64], first: f64, step: f64) -> FormulaResult<Vec<usize>> {
    let mut positions = Vec::with_capacity(times.len());
    for &time in times {
        let position = excel_integer(((time - first) / step).round_ties_even())?;
        positions.push(usize::try_from(position).map_err(|_before_first| FormulaError::Num)?);
    }
    Ok(positions)
}

/// The values on a grid of steps, missing steps filled; `#NUM!` when more
/// than 30% of the steps have no point.
fn filled_grid(
    positions: &[usize],
    points: &[f64],
    completion: Completion,
) -> FormulaResult<Vec<f64>> {
    let length = positions.iter().copied().max().map_or(0, |last| last + 1);
    let size = f64_from_usize(length);
    let allowed = MISSING_SHARE * size + MISSING_SLACK;
    if f64_from_usize(length.saturating_sub(points.len())) > allowed {
        return Err(FormulaError::Num);
    }
    let mut grid = vec![f64::NAN; length];
    for (&position, &point) in positions.iter().zip(points) {
        if let Some(slot) = grid.get_mut(position) {
            *slot = point;
        }
    }
    let missing = grid.iter().filter(|value| value.is_nan()).count();
    if f64_from_usize(missing) > allowed {
        return Err(FormulaError::Num);
    }
    match completion {
        Completion::Zeros => {
            for value in grid.iter_mut().filter(|value| value.is_nan()) {
                *value = 0.0;
            }
        }
        Completion::Interpolate => interpolate(&mut grid),
    }
    Ok(grid)
}

/// Fills each run of missing (NaN) steps on the line between the points
/// around it, or with the one neighbor at an end.
fn interpolate(grid: &mut [f64]) {
    let mut start = 0;
    while start < grid.len() {
        if !grid[start].is_nan() {
            start += 1;
            continue;
        }
        let end = grid[start..]
            .iter()
            .position(|value| !value.is_nan())
            .map_or(grid.len(), |offset| start + offset);
        let before = start
            .checked_sub(1)
            .and_then(|index| grid.get(index))
            .copied();
        let after = grid.get(end).copied();
        let span = f64_from_usize(end - start + 1);
        for (offset, slot) in grid[start..end].iter_mut().enumerate() {
            *slot = match (before, after) {
                (Some(low), Some(high)) => low + (high - low) * f64_from_usize(offset + 1) / span,
                (Some(only), None) | (None, Some(only)) => only,
                (None, None) => 0.0,
            };
        }
        start = end;
    }
}
