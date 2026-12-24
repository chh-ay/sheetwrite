//! Depreciation by variable declining balance (`VDB`) and by the French
//! accounting system (`AMORDEGRC`, `AMORLINC`).

use super::super::functions::{ensure, require_arity, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::math::excel_power_of;
use super::arguments::{bool_arg, number_arg};
use super::whole_steps;
use crate::eval::day_count::{Basis, Date};
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    AMORDEGRC,
    AMORLINC,
    VDB,
}

/// The arguments of `function` that take one value: every argument.
/// AMORDEGRC and AMORLINC came from the Analysis ToolPak, so a range there
/// is refused; VDB runs once for each cell of one.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::AMORDEGRC | Function::AMORLINC => ValueArgs::ALL.of_tool_pak(),
        Function::VDB => ValueArgs::ALL,
    }
}

const DEFAULT_FACTOR: f64 = 2.0;
/// How many periods run one by one, with the rounding Excel's own loop has.
/// The later periods of a longer life are one step, so no life runs long.
const SINGLE_PERIODS: f64 = 1_048_576.0;
const DAYS_PER_YEAR: f64 = 365.0;
const DAYS_PER_LEAP_YEAR: f64 = 366.0;
/// AMORDEGRC rounds each result to a whole number after rounding it to
/// 12 decimal places, as Excel does.
const ROUNDING_SCALE: f64 = 1e12;
/// AMORDEGRC takes half of the remaining value when two years of the
/// asset's life remain, within this tolerance.
const LIFE_TOLERANCE: f64 = 1e-4;
const LAST_TWO_YEARS: f64 = 2.0;
/// AMORDEGRC refuses a life of this many years or fewer.
const SHORTEST_LIFE: f64 = 2.0;
const FEBRUARY: i64 = 2;
const LAST_SHARED_FEBRUARY_DAY: i64 = 28;

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    let result = if function == Function::VDB {
        variable_declining_balance(values)
    } else {
        french_depreciation(values, function == Function::AMORDEGRC)
    };

    match result {
        Ok(number) if number.is_finite() => Value::number(number),
        Ok(_) => Value::Error(FormulaError::Num),
        Err(error) => Value::Error(error),
    }
}

/// VDB(cost, salvage, life, `start_period`, `end_period`, [factor],
/// [`no_switch`]). A fraction of a period takes the same fraction of that
/// period's depreciation.
fn variable_declining_balance(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 5, 7)?;

    let asset = Asset {
        cost: number_arg(values, 0, None)?,
        salvage: number_arg(values, 1, None)?,
        life: number_arg(values, 2, None)?,
        factor: number_arg(values, 5, Some(DEFAULT_FACTOR))?,
    };
    let start = number_arg(values, 3, None)?;
    let end = number_arg(values, 4, None)?;
    let no_switch = bool_arg(values, 6, Some(false))?;

    ensure(asset.cost >= 0.0 && asset.salvage >= 0.0)?;
    ensure(asset.life > 0.0 && asset.factor >= 0.0)?;
    ensure((asset.cost / asset.life * asset.factor).is_finite())?;
    ensure(start >= 0.0 && start <= end && end <= asset.life)?;

    if asset.salvage > asset.cost {
        return Ok(asset.appreciation_between(start, end, no_switch));
    }
    if no_switch {
        Ok(asset.declining_between(start, end))
    } else {
        Ok(asset.switching_between(start, end))
    }
}

struct Asset {
    cost: f64,
    salvage: f64,
    life: f64,
    factor: f64,
}

impl Asset {
    /// An asset whose salvage is above its cost: with the switch to straight
    /// line, the whole negative difference falls in the first period and a
    /// fraction of it takes that fraction; without it nothing is
    /// depreciated. `VDB(100,300,10,0,0.5)` is -100 (verified in Excel
    /// 16.0.20625).
    fn appreciation_between(&self, start: f64, end: f64, no_switch: bool) -> f64 {
        let first_period_share = end.min(1.0) - start.min(1.0);
        if no_switch || first_period_share <= 0.0 {
            return 0.0;
        }
        (self.cost - self.salvage) * first_period_share
    }

    /// The share of its value an asset loses in each declining period.
    fn declining_rate(&self) -> f64 {
        (self.factor / self.life).min(1.0)
    }

    /// The value left after `periods` whole periods of declining balance,
    /// down to the salvage value.
    fn declined(&self, periods: f64) -> f64 {
        (self.cost * (periods * (-self.declining_rate()).ln_1p()).exp()).max(self.salvage)
    }

    /// Declining balance only: the sum of DDB over the periods, the first and
    /// last cut to the requested fractions.
    fn declining_between(&self, start: f64, end: f64) -> f64 {
        let rate = self.declining_rate();
        let mut total = 0.0;
        let first = start.floor();

        for step in 0..whole_steps(first + 1.0, end.ceil()) {
            let elapsed = first + step as f64;
            if elapsed - first >= SINGLE_PERIODS {
                let whole_end = end.floor();
                total += self.declined(elapsed) - self.declined(whole_end);
                return total
                    + (self.declined(whole_end) - self.declined(end.ceil())) * (end - whole_end);
            }

            let value = self.cost * excel_power_of(1.0 - rate, elapsed);
            let depreciation = (value * rate).min(value - self.salvage);
            if depreciation <= 0.0 {
                break;
            }
            total += depreciation * period_share(elapsed, start, end);
        }

        total
    }

    /// Declining balance until straight line over the rest of the life gives
    /// more. A start inside a period moves every period: from 2.9 they are
    /// 0 to 0.9, 0.9 to 1.9, and so on.
    fn switching_between(&self, start: f64, end: f64) -> f64 {
        let rate = self.declining_rate();
        let shift = start.fract();
        let mut value = self.cost;
        let mut total = 0.0;
        let mut elapsed = 0.0;

        for step in 0..whole_steps(0.0, end.ceil()) {
            if elapsed >= end {
                break;
            }
            let left = value - self.salvage;
            let declining = (value * rate).min(left);
            let straight_line = left / (self.life - elapsed);

            if declining < left && straight_line > declining {
                return total + straight_line * (end - start.max(elapsed));
            }
            if declining <= 0.0 {
                break;
            }
            if elapsed >= SINGLE_PERIODS {
                return total + self.long_switching(value, elapsed, start, end);
            }

            if elapsed >= start {
                total += declining * (end - elapsed).min(1.0);
            }
            if step == 0 && shift > 0.0 {
                value -= declining * shift;
                elapsed = shift;
            } else {
                value -= declining;
                elapsed += 1.0;
            }
        }

        total
    }

    /// [`Self::switching_between`] past [`SINGLE_PERIODS`], from an asset
    /// worth `value` after `elapsed` periods.
    #[expect(
        clippy::while_float,
        reason = "a bisection: every step moves one end to a whole number between them, so it ends"
    )]
    fn long_switching(&self, value: f64, elapsed: f64, start: f64, end: f64) -> f64 {
        let log_kept = (-self.declining_rate()).ln_1p();
        let life = self.life - elapsed;
        let declined = |periods: f64| (value * (periods * log_kept).exp()).max(self.salvage);
        let switches = |periods: f64| {
            let left = declined(periods) - self.salvage;
            left / (life - periods) > declined(periods) * self.declining_rate() || left <= 0.0
        };

        let (mut before, mut switch) = (0.0, (end - elapsed).ceil());
        while switch - before > 1.0 {
            let middle = (before + (switch - before) / 2.0).floor();
            if middle <= before || middle >= switch {
                break;
            }
            if switches(middle) {
                switch = middle;
            } else {
                before = middle;
            }
        }

        let lost_after = |periods: f64| {
            let whole = periods.floor().min(switch);
            let left = declined(whole);
            let next_loss = if whole < switch {
                left - declined(whole + 1.0)
            } else if whole < life {
                (left - self.salvage) / (life - whole)
            } else {
                0.0
            };
            value - left + next_loss * (periods - whole)
        };
        lost_after(end - elapsed) - lost_after(start.max(elapsed) - elapsed)
    }
}

/// The part of the whole period after `elapsed` periods that lies between
/// `start` and `end`.
fn period_share(elapsed: f64, start: f64, end: f64) -> f64 {
    end.min(elapsed + 1.0) - start.max(elapsed)
}

/// `total` after adding `term` to it `count` times, bit for bit what the
/// additions one by one give. While the sum stays between two powers of two,
/// every addition rounds to the same step, so all of them are one product:
/// `VDB(1000,10,1E7,0,1E7)` keeps the rounding error Excel's sum has.
#[expect(
    clippy::while_float,
    reason = "every step takes at least 1 off `count` or leaves `total` as it was, which returns"
)]
fn add_repeatedly(mut total: f64, term: f64, mut count: f64) -> f64 {
    let power_of = |sum: f64| f64::from_bits(sum.to_bits() & f64::INFINITY.to_bits());

    while count >= 1.0 {
        let before = total;
        total += term;
        count -= 1.0;
        if total == before {
            return total;
        }

        // An addition that is a tie rounds to an even sum. From there on
        // every tie rounds the same way, so the step is only fixed after
        // one addition between the same two powers.
        let power = power_of(total);
        if power != power_of(before) {
            continue;
        }
        let step = (total + term) - total;
        let bound = if (step > 0.0) == (total > 0.0) {
            2.0 * power.max(f64::MIN_POSITIVE / 2.0)
        } else {
            power
        };
        let steps = ((bound.copysign(total) - total) / step - 1.0)
            .floor()
            .min(count);

        if steps >= 1.0 {
            total += steps * step;
            count -= steps;
        }
    }

    total
}

/// AMORDEGRC and AMORLINC(cost, `date_purchased`, `first_period`, salvage,
/// period, rate, [basis]). The actual/360 basis is `#NUM!`.
fn french_depreciation(values: &FuncAccumulator, is_degressive: bool) -> FormulaResult<f64> {
    require_arity(values, 6, 7)?;

    let cost = number_arg(values, 0, None)?;
    let purchased = Date::from_serial(number_arg(values, 1, None)?)?;
    let first_period = Date::from_serial(number_arg(values, 2, None)?)?;
    let salvage = number_arg(values, 3, None)?;
    let period = number_arg(values, 4, None)?;
    let rate = number_arg(values, 5, None)?;
    let basis = Basis::from_number(number_arg(values, 6, Some(0.0))?)?;

    ensure(cost >= 0.0 && salvage >= 0.0 && salvage < cost)?;
    ensure(period >= 0.0 && rate > 0.0 && purchased < first_period)?;
    ensure(basis != Basis::Actual360)?;

    let asset = FrenchAsset {
        cost,
        purchased,
        first_period,
        salvage,
        basis,
    };

    if is_degressive {
        // Microsoft's page also refuses a life of 2 to 3 and of 4 to 5
        // years; Excel calculates both.
        ensure(1.0 / rate > SHORTEST_LIFE)?;

        Ok(asset.degressive(period, rate))
    } else {
        Ok(asset.linear(period, rate))
    }
}

struct FrenchAsset {
    cost: f64,
    purchased: Date,
    first_period: Date,
    salvage: f64,
    basis: Basis,
}

impl FrenchAsset {
    /// The depreciation of the first, partial period, and the number of
    /// periods in the asset's life. When the basis counts no days from the
    /// purchase to the end of the first period, the first period
    /// depreciates a whole period at `rate` and adds no period.
    fn first_depreciation(&self, rate: f64, life: f64) -> (f64, f64) {
        let year_days = match self.basis {
            Basis::ActualActual if self.purchased.is_leap_year() => DAYS_PER_LEAP_YEAR,
            Basis::ActualActual => DAYS_PER_YEAR,
            Basis::UsThirty | Basis::Actual360 | Basis::Actual365 | Basis::EuropeanThirty => {
                self.basis.year_days(self.purchased, self.purchased)
            }
        };
        let start = self.shared_february_day(self.purchased);
        let end = self.shared_february_day(self.first_period);
        let share = self.basis.days(start, end) / year_days * rate * self.cost;

        let (depreciation, periods) = if share == 0.0 {
            (self.cost * rate, life)
        } else {
            (share, life + 1.0)
        };

        (depreciation.min(self.cost - self.salvage), periods)
    }

    /// The actual-day bases count 28 and 29 February of a leap year as 28
    /// February.
    const fn shared_february_day(&self, date: Date) -> Date {
        let is_actual = matches!(self.basis, Basis::ActualActual | Basis::Actual365);

        if is_actual
            && date.is_leap_year()
            && date.month() == FEBRUARY
            && date.day() >= LAST_SHARED_FEBRUARY_DAY
        {
            date.with_day(LAST_SHARED_FEBRUARY_DAY)
        } else {
            date
        }
    }

    /// AMORLINC: the same depreciation each period until the value left
    /// reaches the salvage value.
    fn linear(&self, period: f64, rate: f64) -> f64 {
        let life = (1.0 / rate).ceil();

        if self.cost == self.salvage || period > life {
            return 0.0;
        }

        let (first, _) = self.first_depreciation(rate, life);

        if period == 0.0 {
            return first;
        }

        let depreciation = rate * self.cost;
        let whole_periods = period.floor();
        if whole_periods == 0.0 {
            return depreciation;
        }

        let left = add_repeatedly(
            self.cost - self.salvage - first,
            -depreciation,
            whole_periods - 1.0,
        );

        depreciation.min(left).max(0.0)
    }

    /// AMORDEGRC: a declining rate scaled by a coefficient for the asset
    /// life. When two years of the life remain, the first of them takes half
    /// the remaining value and the last takes the rest.
    fn degressive(&self, period: f64, rate: f64) -> f64 {
        let whole_life = (1.0 / rate).ceil();

        if self.cost == self.salvage || period > whole_life {
            return 0.0;
        }

        let period_rate = rate * life_coefficient(whole_life);
        let (unrounded_first, life) = self.first_depreciation(period_rate, whole_life);
        let first = excel_round(unrounded_first);

        if period == 0.0 {
            return first;
        }

        let last_year = period.floor();
        // Years count from the second.
        let halving_year = life - LAST_TWO_YEARS - 1.0;
        let mut balance = DegressiveBalance {
            remaining: self.cost - first,
            salvage: self.salvage,
            rate: period_rate,
            halving_year,
        };
        // A period between 0 and 1 gives the value left after the first
        // (verified in Excel 16.0.20625).
        let mut depreciation = balance.remaining;
        let mut year = 1.0;

        for _ in 0..whole_steps(1.0, last_year.min(SINGLE_PERIODS)) {
            depreciation = balance.depreciate(year);
            year += 1.0;
        }

        let resumed = last_year.min(halving_year);
        if resumed > year {
            balance.remaining *= ((resumed - year) * (-period_rate).ln_1p()).exp();
            year = resumed;
        }
        for step in 0..whole_steps(year, last_year) {
            depreciation = balance.depreciate(year + step as f64);
        }

        excel_round(depreciation)
    }
}

/// The value AMORDEGRC has left to depreciate, year by year.
struct DegressiveBalance {
    remaining: f64,
    salvage: f64,
    rate: f64,
    /// The first of the last two years of the life.
    halving_year: f64,
}

impl DegressiveBalance {
    /// The depreciation of `year`, taken off what remains.
    fn depreciate(&mut self, year: f64) -> f64 {
        let is_halving = (self.halving_year - year).abs() < LIFE_TOLERANCE;
        let declining = self.remaining * if is_halving { 0.5 } else { self.rate };

        if is_halving {
            self.rate = 1.0;
        }

        let depreciation = if self.remaining < self.salvage {
            0.0
        } else {
            declining
        };
        self.remaining -= depreciation;
        depreciation
    }
}

/// The AMORDEGRC coefficient for an asset life in years.
fn life_coefficient(life: f64) -> f64 {
    if (3.0..=4.0).contains(&life) {
        1.5
    } else if (5.0..=6.0).contains(&life) {
        2.0
    } else if life > 6.0 {
        2.5
    } else {
        1.0
    }
}

fn excel_round(number: f64) -> f64 {
    ((number * ROUNDING_SCALE).round() / ROUNDING_SCALE).round()
}
