//! The evenly spaced series FORECAST.ETS fits, read from its values and
//! timeline: pairs whose timeline or value is not a number are dropped,
//! points on one date are aggregated, and missing steps are filled.

use super::calendar_units::{months_per_step, step_after, steps_between};
use super::date_order::{sort_by_date, Point};
use super::usual_gap::{shortest_first, usual_gap};
use crate::convert::{div_floor, excel_integer, f64_from_usize, rem_floor};
use crate::eval::date::date_parts;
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

/// An evenly spaced series and where its timeline puts it.
#[derive(Debug)]
pub(super) struct Series {
    /// The value at each step, missing steps filled.
    pub(super) values: Vec<f64>,
    /// The usual gap between timeline values, which FORECAST.ETS.STAT shows
    /// as statistic 8.
    pub(super) step: f64,
    first: f64,
    last: f64,
    /// The months per step when steps follow the calendar.
    months: Option<i64>,
}

impl Series {
    pub(super) fn read(
        values: &[FuncValue],
        timeline: &[FuncValue],
        completion: Completion,
        aggregation: Aggregation,
    ) -> FormulaResult<Self> {
        if values.len() != timeline.len() {
            return Err(FormulaError::Na);
        }
        let mut points = kept_points(values, timeline, aggregation)?;
        if points.len() < 2 {
            return Err(FormulaError::DivZero);
        }
        sort_by_date(&mut points);
        let dates = aggregate_dates(&points, aggregation);
        let times: Vec<f64> = dates.iter().map(|date| date.time).collect();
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

        let sorted_gaps = shortest_first(&gaps);
        let step = usual_gap(&sorted_gaps)?;
        let are_dates = first > 0.0 && date_parts(last).is_some();
        let months = months_per_step(&sorted_gaps, step).filter(|_| are_dates);
        let positions = step_positions(&times, |days| {
            months.map_or_else(
                || (days / step).round_ties_even(),
                |count| step_after(days, count),
            )
        })?;

        let unit = if months.is_some() { 1.0 } else { step };
        let values = filled_grid(&positions, &dates, completion, unit)?;

        Ok(Self {
            values,
            step,
            first,
            last,
            months,
        })
    }

    /// The steps from the last point to `target`, fractional between steps.
    pub(super) fn horizon(&self, target: f64) -> FormulaResult<f64> {
        let (horizon, position) = match self.months {
            Some(months) => {
                let horizon = steps_between(self.last, target, months)?;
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
}

fn kept_points(
    values: &[FuncValue],
    timeline: &[FuncValue],
    aggregation: Aggregation,
) -> FormulaResult<Vec<Point>> {
    let mut points = Vec::with_capacity(values.len());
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
        points.push(Point { time, value: kept });
    }
    Ok(points)
}

fn aggregate_dates(points_by_date: &[Point], aggregation: Aggregation) -> Vec<Point> {
    let mut group = Vec::new();
    points_by_date
        .chunk_by(|earlier, later| earlier.time == later.time)
        .filter_map(|date| {
            group.clear();
            group.extend(date.iter().map(|point| point.value));
            date.first().map(|point| Point {
                time: point.time,
                value: aggregate(&mut group, aggregation),
            })
        })
        .collect()
}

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

/// Excel adds from the last value to the first.
fn total(values: &[f64]) -> f64 {
    values.iter().rfold(0.0, |sum, value| sum + value)
}

/// Each timeline value's step from the first, where `step_after` gives the
/// step a distance from the first value reaches.
fn step_positions(times: &[f64], step_after: impl Fn(f64) -> f64) -> FormulaResult<Vec<usize>> {
    let first = times.first().copied().unwrap_or(0.0);
    times
        .iter()
        .map(|time| {
            let position = excel_integer(step_after(time - first))?;
            usize::try_from(position).map_err(|_before_first| FormulaError::Num)
        })
        .collect()
}

/// `unit` is the timeline length of a step.
fn filled_grid(
    positions: &[usize],
    dates: &[Point],
    completion: Completion,
    unit: f64,
) -> FormulaResult<Vec<f64>> {
    let length = positions.iter().copied().max().map_or(0, |last| last + 1);
    let size = f64_from_usize(length);
    let allowed = MISSING_SHARE * size + MISSING_SLACK;
    if f64_from_usize(length.saturating_sub(dates.len())) > allowed {
        return Err(FormulaError::Num);
    }
    let mut grid = vec![f64::NAN; length];
    for (&position, date) in positions.iter().zip(dates) {
        if let Some(slot) = grid.get_mut(position) {
            *slot = date.value;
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
        Completion::Interpolate => interpolate(&mut grid, unit),
    }
    Ok(grid)
}

/// Fills each run of missing (NaN) steps on the line between the points
/// around it, as `low + (high - low)·elapsed / span` in timeline units, or
/// with the one neighbor at an end.
fn interpolate(grid: &mut [f64], unit: f64) {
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
        let span = f64_from_usize(end - start + 1) * unit;
        for (offset, slot) in grid[start..end].iter_mut().enumerate() {
            *slot = match (before, after) {
                (Some(low), Some(high)) => {
                    (high - low) * (f64_from_usize(offset + 1) * unit) / span + low
                }
                (Some(only), None) | (None, Some(only)) => only,
                (None, None) => 0.0,
            };
        }
        start = end;
    }
}
