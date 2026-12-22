//! Timelines that step by months, quarters, half-years or years. Excel
//! decides from the lengths of the gaps alone, whatever month the timeline
//! starts in, and takes days for gaps no calendar would repeat.

use crate::convert::{div_floor, excel_integer, f64_from_i64};
use crate::eval::date::{date_parts, date_serial};
use crate::types::{FormulaError, FormulaResult};

const MONTHS_PER_YEAR: i64 = 12;
const YEAR_DAYS: f64 = 365.25;
const MONTH_DAYS: f64 = 30.4375;

struct Unit {
    months: i64,
    shortest: f64,
    longest: f64,
}

const fn unit(months: i64, shortest: f64, longest: f64) -> Unit {
    Unit {
        months,
        shortest,
        longest,
    }
}

/// A gap of `days` that repeats more often goes by days.
struct Repeats {
    days: f64,
    months: i64,
    most: usize,
}

const fn repeats(days: f64, months: i64, most: usize) -> Repeats {
    Repeats { days, months, most }
}

const IDENTICAL_GAPS: [Repeats; 8] = [
    repeats(30.0, 1, 3),
    repeats(31.0, 1, 3),
    repeats(90.0, 3, 2),
    repeats(91.0, 3, 3),
    repeats(92.0, 3, 3),
    repeats(182.0, 6, 2),
    repeats(183.0, 6, 2),
    repeats(184.0, 6, 2),
];

/// The median of mixed gaps for each unit below a year.
const MEDIAN_GAPS: [Unit; 3] = [
    unit(1, 29.0, 31.0),
    unit(3, 90.0, 92.0),
    unit(6, 181.0, 184.0),
];

/// How far the usual gap may be from the unit's mean length.
const USUAL_GAP_SLACK: f64 = 0.05;

/// This many of the longest month or quarter need a shorter one among them.
const LONGEST_REPEATS: usize = 5;

/// How much shorter that one may be.
const SHORTER_SHARE: f64 = 0.93;

/// The months in a step, or `None` when steps are days. `gaps` has the
/// shortest first, and `usual` is their usual gap.
pub(super) fn months_per_step(gaps: &[f64], usual: f64) -> Option<i64> {
    let (&shortest, &longest) = (gaps.first()?, gaps.last()?);

    if shortest == longest {
        return IDENTICAL_GAPS
            .iter()
            .find(|gap| gap.days == longest)
            .map_or_else(
                || months_in_years(longest, 0.0),
                |gap| (gaps.len() <= gap.most).then_some(gap.months),
            );
    }

    let median = median(gaps)?;
    let months = MEDIAN_GAPS
        .iter()
        .find(|unit| (unit.shortest..=unit.longest).contains(&median))
        .map(|unit| unit.months)
        .or_else(|| months_in_years(median, 1.0))?;

    let mean = f64_from_i64(months) * MONTH_DAYS;
    let is_near = (usual - mean).abs() <= USUAL_GAP_SLACK * mean;
    (is_near && !repeats_the_longest(gaps, months)).then_some(months)
}

/// The months in a gap of whole years. It may be two days off, and one more
/// for each doubling of the years; `shorter_by` adds to that below.
fn months_in_years(gap: f64, shorter_by: f64) -> Option<i64> {
    let years = excel_integer((gap / YEAR_DAYS).round()).ok()?;
    let slack = f64::from(2 + years.checked_ilog2()?);
    let middle = (f64_from_i64(years) * YEAR_DAYS).floor();

    (middle - slack - shorter_by..=middle + slack)
        .contains(&gap)
        .then_some(years * MONTHS_PER_YEAR)
}

/// Whether the longest month or quarter comes up more often than a calendar
/// allows without a shorter one.
fn repeats_the_longest(gaps: &[f64], months: i64) -> bool {
    let longest = match months {
        1 => 31.0,
        3 => 92.0,
        _ => return false,
    };

    let repeats = gaps.iter().filter(|&&gap| gap == longest).count();
    repeats >= LONGEST_REPEATS
        && !gaps
            .iter()
            .any(|gap| (SHORTER_SHARE * longest..longest).contains(gap))
}

fn median(gaps: &[f64]) -> Option<f64> {
    let upper = gaps.get(div_floor(gaps.len(), 2))?;
    let lower = gaps.get(div_floor(gaps.len().checked_sub(1)?, 2))?;

    Some((lower + upper) / 2.0)
}

/// The step of a date `days` after the first one.
pub(super) fn step_after(days: f64, months: i64) -> f64 {
    (days / (f64_from_i64(months) * MONTH_DAYS) + 0.5).floor()
}

/// The steps from `last` to `target`. Whole steps land on the last date's day
/// of the month and time of day, as DATE carries an overflowing day, and the
/// days between them are shared evenly.
pub(super) fn steps_between(last: f64, target: f64, months: i64) -> FormulaResult<f64> {
    let from = date_parts(last).ok_or(FormulaError::Num)?;
    let to = date_parts(target).ok_or(FormulaError::Num)?;

    let landing = |steps: i64| -> FormulaResult<f64> {
        let month = steps
            .checked_mul(months)
            .and_then(|offset| offset.checked_add(from.month))
            .ok_or(FormulaError::Num)?;

        Ok(date_serial(from.year, month, from.day)? + last.fract())
    };

    let month_gap = (to.year - from.year) * MONTHS_PER_YEAR + to.month - from.month;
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

    Ok(f64_from_i64(steps) + (target - below) / (above - below))
}
