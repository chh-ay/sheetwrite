//! Excel's securities functions: coupon dates, accrued interest, bond
//! prices, yields and durations, discounted securities and Treasury bills.
//!
//! Each function follows its Microsoft Support page for arguments and
//! errors. Dates are truncated serials, `frequency` is 1, 2 or 4, and
//! `basis` selects one of Excel's day-count bases.
//!
//! The first argument with an error gives the result. Some functions read
//! their last argument before the others, as Excel does (verified in Excel
//! 16.0.20625).

mod coupons;
mod odd;

use super::super::functions::{ensure, require_arity, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::arguments::{bool_arg, number_arg};
use crate::eval::day_count::{actual_days, days_360_us, Basis, Date, MONTHS_PER_YEAR};
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};
use coupons::{period_months, Coupons};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    ACCRINT,
    ACCRINTM,
    COUPDAYBS,
    COUPDAYS,
    COUPDAYSNC,
    COUPNCD,
    COUPNUM,
    COUPPCD,
    DISC,
    DURATION,
    INTRATE,
    MDURATION,
    ODDFPRICE,
    ODDFYIELD,
    ODDLPRICE,
    ODDLYIELD,
    PRICE,
    PRICEDISC,
    PRICEMAT,
    RECEIVED,
    TBILLEQ,
    TBILLPRICE,
    TBILLYIELD,
    YIELD,
    YIELDDISC,
    YIELDMAT,
}

/// The arguments of `function` that take one value: every argument, as in the
/// rest of the Analysis ToolPak. Only the method of ACCRINT is TRUE or FALSE.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    let arguments = ValueArgs::ALL.of_tool_pak();
    if matches!(function, Function::ACCRINT) {
        arguments.taking_logicals_at(ACCRINT_METHOD_ARGUMENT)
    } else {
        arguments
    }
}

/// The place of `calc_method` in ACCRINT.
const ACCRINT_METHOD_ARGUMENT: usize = 7;
/// Prices and yields are per 100 of face value.
const FACE_VALUE: f64 = 100.0;
/// The par value that ACCRINT and ACCRINTM use when the argument is empty.
const DEFAULT_PAR: f64 = 1_000.0;
/// Treasury bill rates use a 360-day year.
const BILL_YEAR_DAYS: f64 = 360.0;
/// A Treasury bill of more than half a year has a semiannual coupon
/// equivalent, which TBILLEQ solves as a quadratic.
const BILL_HALF_YEAR_DAYS: f64 = 182.0;
const DAYS_PER_YEAR: f64 = 365.0;
const DAYS_PER_LEAP_YEAR: f64 = 366.0;
/// The same iteration limit as XIRR and RATE.
const SOLVER_MAX_ITERATIONS: usize = 100;
const SOLVER_TOLERANCE: f64 = 1e-10;
const BISECTION_MAX_ITERATIONS: usize = 200;
/// Bracket search: start width, growth factor and tries.
const BRACKET_SHIFT: f64 = 0.01;
const BRACKET_GROWTH: f64 = 1.6;
const BRACKET_MAX_TRIES: usize = 60;
const LOWEST_RATE: f64 = -1.0;

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    match calculate(function, values) {
        Ok(number) if number.is_finite() => Value::number(number),
        Ok(_) => Value::Error(FormulaError::Num),
        Err(error) => Value::Error(error),
    }
}

fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    match function {
        Function::COUPDAYBS
        | Function::COUPDAYS
        | Function::COUPDAYSNC
        | Function::COUPNCD
        | Function::COUPNUM
        | Function::COUPPCD => coupon(function, values),
        Function::ACCRINT => accrued_interest(values),
        Function::ACCRINTM => accrued_at_maturity(values),
        Function::PRICE => price(values),
        Function::YIELD => bond_yield(values),
        Function::DURATION | Function::MDURATION => {
            duration(values, function == Function::MDURATION)
        }
        Function::DISC
        | Function::INTRATE
        | Function::PRICEDISC
        | Function::RECEIVED
        | Function::YIELDDISC => discounted(function, values),
        Function::PRICEMAT | Function::YIELDMAT => {
            interest_at_maturity(values, function == Function::PRICEMAT)
        }
        Function::TBILLEQ | Function::TBILLPRICE | Function::TBILLYIELD => {
            treasury_bill(function, values)
        }
        Function::ODDFPRICE | Function::ODDFYIELD => {
            odd::first_period(values, function == Function::ODDFYIELD)
        }
        Function::ODDLPRICE | Function::ODDLYIELD => {
            odd::last_period(values, function == Function::ODDLYIELD)
        }
    }
}

#[inline(never)]
fn date_arg(values: &FuncAccumulator, index: usize) -> Result<Date, FormulaError> {
    Date::from_serial(number_arg(values, index, None)?)
}

/// Reads a truncated `frequency`: 1 (annual), 2 (semiannual) or 4
/// (quarterly). Any other value is `#NUM!`.
#[inline(never)]
fn frequency_arg(values: &FuncAccumulator, index: usize) -> FormulaResult<f64> {
    let frequency = number_arg(values, index, None)?.trunc();

    ensure(frequency == 1.0 || frequency == 2.0 || frequency == 4.0)?;

    Ok(frequency)
}

#[inline(never)]
fn basis_arg(values: &FuncAccumulator, index: usize) -> Result<Basis, FormulaError> {
    Basis::from_number(number_arg(values, index, Some(0.0))?)
}

/// COUPDAYBS, COUPDAYS, COUPDAYSNC, COUPNCD, COUPNUM and COUPPCD.
#[inline(never)]
fn coupon(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 3, 4)?;

    let settlement = date_arg(values, 0)?;
    let maturity = date_arg(values, 1)?;
    let frequency = frequency_arg(values, 2)?;
    let basis = basis_arg(values, 3)?;

    ensure(settlement < maturity)?;

    let coupons = Coupons::find(settlement, maturity, frequency);

    Ok(if function == Function::COUPDAYBS {
        basis.days(coupons.excel_previous(), coupons.settlement)
    } else if function == Function::COUPDAYS {
        basis.period_days(coupons.previous, coupons.same_day_next(), frequency)
    } else if function == Function::COUPDAYSNC {
        coupons.days_after_settlement(basis)
    } else if function == Function::COUPNCD {
        coupons.next.serial()
    } else if function == Function::COUPPCD {
        coupons.excel_previous().serial()
    } else {
        ensure(!coupons.starts_before_excel_dates())?;
        coupons.remaining
    })
}

/// ACCRINT(issue, `first_interest`, settlement, rate, par, frequency,
/// [basis], [`calc_method`]).
#[inline(never)]
fn accrued_interest(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 6, 8)?;

    // A text isn't a method, not even "TRUE" (verified in Excel 16.0.20625).
    if matches!(
        values.arg_value(ACCRINT_METHOD_ARGUMENT),
        Some(Value::Text(_))
    ) {
        return Err(FormulaError::Value);
    }
    let is_from_issue = bool_arg(values, ACCRINT_METHOD_ARGUMENT, Some(true))?;
    let issue = date_arg(values, 0)?;
    let first_interest = date_arg(values, 1)?;
    let settlement = date_arg(values, 2)?;
    let rate = number_arg(values, 3, None)?;
    let par = number_arg(values, 4, Some(DEFAULT_PAR))?;
    let frequency = frequency_arg(values, 5)?;
    let basis = basis_arg(values, 6)?;

    ensure(rate > 0.0 && par > 0.0 && issue < settlement && first_interest > Date::DAY_ZERO)?;

    let accrual = Accrual {
        issue,
        first_interest,
        settlement,
        frequency,
        basis,
        is_from_issue,
    };

    Ok(par * rate / frequency * accrual.periods()?)
}

/// The interest periods of ACCRINT, which `first_interest` sets in both
/// directions.
struct Accrual {
    issue: Date,
    first_interest: Date,
    settlement: Date,
    frequency: f64,
    basis: Basis,
    /// `calc_method`. FALSE leaves out the whole periods before the first
    /// interest date.
    is_from_issue: bool,
}

/// An interest period, from one coupon date to the next.
#[derive(Clone, Copy)]
struct Period {
    start: Date,
    end: Date,
}

impl Accrual {
    fn periods(&self) -> FormulaResult<f64> {
        let mut first = Period {
            start: self.step(self.first_interest, -1),
            end: self.first_interest,
        };
        let period_days = self
            .basis
            .period_days(first.start, first.end, self.frequency);

        // A first interest date that has passed at issue stands for the first
        // coupon date after the issue.
        while first.end <= self.issue {
            first = Period {
                start: first.end,
                end: self.next_date(first.end)?,
            };
        }

        // The order of the additions gives Excel's last digit most often.
        let to_first_interest =
            self.add_periods_before(first.start, self.share_of(first, period_days))?;

        Ok(to_first_interest + self.periods_after(first.end, period_days)?)
    }

    fn step(&self, date: Date, periods: i64) -> Date {
        date.add_months(
            periods * period_months(self.frequency),
            self.first_interest.is_last_day_of_month(),
        )
    }

    /// The coupon date after `date`. Counting from the issue date needs each
    /// one, so there a date after the year 9999 is `#NUM!`.
    fn next_date(&self, date: Date) -> FormulaResult<Date> {
        let next = self.step(date, 1);

        ensure(!(self.is_from_issue && next.is_after_excel_dates()))?;

        Ok(next)
    }

    /// Adds the periods from the issue date to `end` to `held`: a share of
    /// the one that holds the issue date, and the whole ones after it. `#NUM!`
    /// when one of them starts before serial 0 (verified in Excel 16.0.20625).
    fn add_periods_before(&self, end: Date, held: f64) -> FormulaResult<f64> {
        let mut period = Period { start: end, end };
        let mut periods = held;

        while period.start > self.issue {
            period = Period {
                start: self.step(period.start, -1),
                end: period.start,
            };

            periods += if period.start < self.issue {
                self.basis.days(self.issue, period.end) / self.early_period_days(period)
            } else if self.is_from_issue {
                1.0
            } else {
                0.0
            };
        }

        ensure(period.start >= Date::DAY_ZERO)?;

        Ok(periods)
    }

    /// The length of a period before the first interest date, as Excel counts
    /// it for each basis.
    fn early_period_days(&self, period: Period) -> f64 {
        if self.basis == Basis::EuropeanThirty {
            self.basis.days(period.start, period.end)
        } else {
            self.basis
                .period_days(period.start, period.end, self.frequency)
        }
    }

    /// The share of the first interest period, up to the settlement date.
    /// `period_days` is the length of the period before `first_interest`.
    fn share_of(&self, period: Period, period_days: f64) -> f64 {
        let start = period.start.max(self.issue);

        if self.settlement <= period.end {
            return self.basis.days(start, self.settlement) / period_days;
        }

        if self.is_from_issue {
            return if start == period.start {
                1.0
            } else {
                self.basis.days(start, period.end)
                    / self
                        .basis
                        .period_days(period.start, period.end, self.frequency)
            };
        }

        let days = if self.basis == Basis::UsThirty {
            days_360_us(start, period.end, true)
        } else {
            self.basis.days(start, period.end)
        };

        days / period_days
    }

    /// The periods from `date` to the settlement date. From the issue date,
    /// Excel counts whole periods and the days of the last one; otherwise it
    /// divides all days at once.
    fn periods_after(&self, date: Date, period_days: f64) -> FormulaResult<f64> {
        if self.settlement <= date {
            return Ok(0.0);
        }

        let mut start = date;
        let mut periods = 0.0;

        if self.is_from_issue {
            let mut end = self.next_date(start)?;

            while end < self.settlement {
                periods += 1.0;
                start = end;
                end = self.next_date(start)?;
            }
        }

        Ok(periods + self.basis.days(start, self.settlement) / period_days)
    }
}

/// ACCRINTM(issue, settlement, rate, par, [basis]).
#[inline(never)]
fn accrued_at_maturity(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 4, 5)?;

    let issue = date_arg(values, 0)?;
    let settlement = date_arg(values, 1)?;
    let rate = number_arg(values, 2, None)?;
    let par = number_arg(values, 3, Some(DEFAULT_PAR))?;
    let basis = basis_arg(values, 4)?;

    ensure(rate > 0.0 && par > 0.0 && issue < settlement)?;

    let days = basis.days(issue, settlement);
    let year_days = basis.year_days(issue, settlement);

    Ok(par * rate * days / year_days)
}

/// A coupon bond between settlement and maturity.
struct Bond {
    rate: f64,
    redemption: f64,
    frequency: f64,
    /// Coupons payable from settlement to maturity.
    coupons: f64,
    /// Days from the previous coupon date to settlement.
    accrued_days: f64,
    /// Days in the coupon period that holds the settlement date.
    period_days: f64,
    /// Days from settlement to the next coupon date.
    days_to_coupon: f64,
    /// The length of the last coupon period in YIELD: its real days when the
    /// basis counts real days against a year of 360 or 365.
    last_period_days: f64,
}

impl Bond {
    fn read(values: &FuncAccumulator, frequency_index: usize) -> FormulaResult<(Self, f64)> {
        let basis = basis_arg(values, frequency_index + 1)?;
        let settlement = date_arg(values, 0)?;
        let maturity = date_arg(values, 1)?;
        let rate = number_arg(values, 2, None)?;
        let yield_or_price = number_arg(values, 3, None)?;
        let redemption = number_arg(values, 4, None)?;
        let frequency = frequency_arg(values, frequency_index)?;

        ensure(settlement < maturity)?;

        let coupons = Coupons::find(settlement, maturity, frequency);
        ensure(!coupons.starts_before_excel_dates())?;

        let accrued_days = coupons.days_before_settlement(basis);
        let days_to_coupon = basis.days(settlement, coupons.next);
        let period_days = basis.period_days(coupons.previous, coupons.next, frequency);

        let bond = Self {
            rate,
            redemption,
            frequency,
            coupons: coupons.remaining,
            accrued_days,
            period_days,
            days_to_coupon,
            last_period_days: match basis {
                Basis::Actual360 | Basis::Actual365 => accrued_days + days_to_coupon,
                Basis::UsThirty | Basis::ActualActual | Basis::EuropeanThirty => period_days,
            },
        };

        Ok((bond, yield_or_price))
    }

    fn coupon(&self) -> f64 {
        FACE_VALUE * self.rate / self.frequency
    }

    /// The share of the current period left after settlement.
    fn remaining_share(&self) -> f64 {
        (self.period_days - self.accrued_days) / self.period_days
    }

    /// The usual estimate of the yield: a year's coupon and its share of the
    /// gain, against the average of the price and the face value. YIELD's
    /// search starts here, also when the redemption isn't the face value.
    fn estimated_yield(&self, price: f64) -> f64 {
        let years = (self.coupons - 1.0 + self.remaining_share()) / self.frequency;
        (FACE_VALUE * self.rate + (FACE_VALUE - price) / years) / f64::midpoint(FACE_VALUE, price)
    }

    /// The clean price per 100 for an annual yield, as PRICE defines it.
    #[inline(never)]
    fn price(&self, annual_yield: f64) -> f64 {
        let coupon = self.coupon();
        let accrued = coupon * self.accrued_days / self.period_days;
        let remaining = self.remaining_share();

        if self.coupons == 1.0 {
            let discount = 1.0 + remaining * annual_yield / self.frequency;

            return (self.redemption + coupon) / discount - accrued;
        }

        let base = 1.0 + annual_yield / self.frequency;
        let mut value = self.redemption / growth(base, self.coupons - 1.0 + remaining);

        for index in 1..=self.coupons as u64 {
            value += coupon / growth(base, index as f64 - 1.0 + remaining);
        }

        value - accrued
    }
}

/// PRICE(settlement, maturity, rate, yld, redemption, frequency, [basis]).
#[inline(never)]
fn price(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 6, 7)?;

    let (bond, annual_yield) = Bond::read(values, 5)?;

    ensure(bond.rate >= 0.0 && annual_yield >= 0.0 && bond.redemption > 0.0)?;

    Ok(bond.price(annual_yield))
}

/// YIELD(settlement, maturity, rate, pr, redemption, frequency, [basis]).
/// With one coupon left the yield has a closed form; otherwise Newton's
/// method solves PRICE for the yield, from the same guess as Excel's.
#[inline(never)]
fn bond_yield(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 6, 7)?;

    let (bond, price) = Bond::read(values, 5)?;

    ensure(bond.rate >= 0.0 && price > 0.0 && bond.redemption > 0.0)?;

    if bond.coupons <= 1.0 {
        let coupon = bond.rate / bond.frequency;
        let accrued = bond.accrued_days / bond.last_period_days * coupon;
        let gain = (bond.redemption / FACE_VALUE + coupon) / (price / FACE_VALUE + accrued) - 1.0;

        return Ok(gain * bond.frequency * bond.last_period_days / bond.days_to_coupon);
    }

    let gap = |annual_yield| bond.price(annual_yield) - price;
    // Excel gives up when a step of its search leaves the yields that have a
    // price, though there is a yield (verified in Excel 16.0.20625). It also
    // finds some yields below -100%. Which ones isn't known, so all are refused.
    newton(&gap, bond.estimated_yield(price))
        .filter(|annual_yield| *annual_yield > LOWEST_RATE)
        .ok_or(FormulaError::Num)
}

/// DURATION and MDURATION(settlement, maturity, coupon, yld, frequency,
/// [basis]): the Macaulay duration, and the modified duration.
#[inline(never)]
fn duration(values: &FuncAccumulator, is_modified: bool) -> FormulaResult<f64> {
    require_arity(values, 5, 6)?;

    let settlement = date_arg(values, 0)?;
    let maturity = date_arg(values, 1)?;
    let rate = number_arg(values, 2, None)?;
    let annual_yield = number_arg(values, 3, None)?;
    let frequency = frequency_arg(values, 4)?;
    let basis = basis_arg(values, 5)?;

    ensure(settlement < maturity && rate >= 0.0 && annual_yield >= 0.0)?;

    let coupons = Coupons::find(settlement, maturity, frequency);
    ensure(!coupons.starts_before_excel_dates())?;
    let period_days = basis.period_days(coupons.previous, coupons.next, frequency);
    let remaining = 1.0 - coupons.days_before_settlement(basis) / period_days;
    let last_time = remaining + coupons.remaining - 1.0;
    let base = annual_yield / frequency + 1.0;
    let redemption = FACE_VALUE / growth(base, last_time);
    let coupon = FACE_VALUE * rate / frequency;
    let mut weighted = last_time * redemption;
    let mut total = redemption;

    for index in 1..=coupons.remaining as u64 {
        let time = index as f64 - 1.0 + remaining;
        let value = coupon / growth(base, time);

        weighted += value * time;
        total += value;
    }

    let macaulay = weighted / total / frequency;

    Ok(if is_modified {
        macaulay / base
    } else {
        macaulay
    })
}

/// DISC, INTRATE, PRICEDISC, RECEIVED and YIELDDISC(settlement, maturity,
/// first, second, [basis]): securities that pay no coupon.
#[inline(never)]
fn discounted(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 4, 5)?;

    let basis = basis_arg(values, 4)?;
    let settlement = date_arg(values, 0)?;
    let maturity = date_arg(values, 1)?;
    let first = number_arg(values, 2, None)?;
    let second = number_arg(values, 3, None)?;

    ensure(settlement < maturity && first > 0.0 && second > 0.0)?;

    let year_share = basis.days(settlement, maturity) / basis.year_days(settlement, maturity);

    if function == Function::DISC {
        Ok((1.0 - first / second) / year_share)
    } else if function == Function::INTRATE || function == Function::YIELDDISC {
        Ok((second - first) / first / year_share)
    } else if function == Function::PRICEDISC {
        Ok(second - first * second * year_share)
    } else {
        let discount = second * year_share;

        ensure(discount < 1.0)?;

        Ok(first / (1.0 - discount))
    }
}

/// PRICEMAT and YIELDMAT(settlement, maturity, issue, rate, yld or pr,
/// [basis]): securities that pay all interest at maturity.
#[inline(never)]
fn interest_at_maturity(values: &FuncAccumulator, is_price: bool) -> FormulaResult<f64> {
    require_arity(values, 5, 6)?;

    let basis = basis_arg(values, 5)?;
    let settlement = date_arg(values, 0)?;
    let maturity = date_arg(values, 1)?;
    let issue = date_arg(values, 2)?;
    let rate = number_arg(values, 3, None)?;
    let yield_or_price = number_arg(values, 4, None)?;

    let is_valid_quote = if is_price {
        yield_or_price >= 0.0
    } else {
        yield_or_price > 0.0
    };

    // The issue must come before settlement (verified in Excel 16.0.20625).
    ensure(issue < settlement && settlement < maturity && rate >= 0.0 && is_valid_quote)?;

    let year_days = basis.year_days(issue, settlement);
    let issue_to_maturity = basis.days(issue, maturity) / year_days;
    let issue_to_settlement = basis.days(issue, settlement) / year_days;
    let settlement_to_maturity = issue_to_maturity - issue_to_settlement;
    let accrued = issue_to_settlement * rate;

    if is_price {
        let value = FACE_VALUE * (1.0 + issue_to_maturity * rate);

        return Ok(value / (1.0 + settlement_to_maturity * yield_or_price) - FACE_VALUE * accrued);
    }

    let price = yield_or_price / FACE_VALUE;
    let gain = issue_to_maturity * rate + 1.0 - price - accrued;

    Ok(gain / (price + accrued) / settlement_to_maturity)
}

/// TBILLEQ, TBILLPRICE and TBILLYIELD(settlement, maturity, discount or
/// pr). Maturity must be at most one year after settlement.
#[inline(never)]
fn treasury_bill(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 3, 3)?;

    let settlement = date_arg(values, 0)?;
    let maturity = date_arg(values, 1)?;
    let rate_or_price = number_arg(values, 2, None)?;

    ensure(settlement < maturity)?;
    ensure(maturity <= settlement.add_months(MONTHS_PER_YEAR, false))?;
    ensure(rate_or_price > 0.0)?;

    let days = actual_days(settlement, maturity);

    if function == Function::TBILLPRICE {
        let price = FACE_VALUE * (1.0 - rate_or_price * days / BILL_YEAR_DAYS);

        ensure(price > 0.0)?;

        Ok(price)
    } else if function == Function::TBILLYIELD {
        Ok((FACE_VALUE - rate_or_price) / rate_or_price * BILL_YEAR_DAYS / days)
    } else {
        bond_equivalent(rate_or_price, days)
    }
}

/// TBILLEQ: the bond-equivalent yield of a Treasury bill.
fn bond_equivalent(discount: f64, days: f64) -> FormulaResult<f64> {
    if days <= BILL_HALF_YEAR_DAYS {
        return Ok(DAYS_PER_YEAR * discount / (BILL_YEAR_DAYS - discount * days));
    }

    let price = 1.0 - discount * days / BILL_YEAR_DAYS;
    ensure(price > 0.0)?;
    let year_days = if days == DAYS_PER_LEAP_YEAR {
        DAYS_PER_LEAP_YEAR
    } else {
        DAYS_PER_YEAR
    };
    let share = days / year_days;
    let linear = 2.0 * share - 1.0;
    let discriminant = share * share - linear * (1.0 - 1.0 / price);

    ensure(discriminant >= 0.0 && linear != 0.0)?;

    Ok(2.0 * (discriminant.sqrt() - share) / linear)
}

/// What one unit grows to over `periods`. NaN when that is too large for a
/// number: Excel gives `#NUM!` then, where dividing by infinity would drop the
/// payment.
fn growth(base: f64, periods: f64) -> f64 {
    let value = base.powf(periods);

    if value.is_infinite() {
        f64::NAN
    } else {
        value
    }
}

fn sign(number: f64) -> i8 {
    if number > 0.0 {
        1
    } else if number < 0.0 {
        -1
    } else {
        0
    }
}

/// Finds a rate where `function` is zero. Newton's method runs first; a
/// root with another sign than the guess is not taken, and a bracket
/// search with bisection runs instead, so the root nearest a positive
/// guess wins.
fn solve(function: &dyn Fn(f64) -> f64, guess: f64) -> FormulaResult<f64> {
    match newton(function, guess) {
        Some(root) if sign(root) == sign(guess) => Ok(root),
        _ => bisect(function, guess),
    }
}

fn newton(function: &dyn Fn(f64) -> f64, guess: f64) -> Option<f64> {
    let mut rate = guess;

    for _ in 0..SOLVER_MAX_ITERATIONS {
        let step = SOLVER_TOLERANCE.sqrt() * rate.abs().max(1.0);
        let slope = (function(rate + step) - function(rate - step)) / (2.0 * step);
        let next = rate - function(rate) / slope;

        if !next.is_finite() {
            return None;
        }

        if (next - rate).abs() < SOLVER_TOLERANCE {
            return Some(next);
        }

        rate = next;
    }

    None
}

fn bisect(function: &dyn Fn(f64) -> f64, guess: f64) -> FormulaResult<f64> {
    ensure(guess > LOWEST_RATE)?;

    let floor = LOWEST_RATE + SOLVER_TOLERANCE;
    let mut lower = (guess - BRACKET_SHIFT).max(floor);
    let mut upper = guess + BRACKET_SHIFT;
    let mut is_bracketed = false;

    for _ in 0..BRACKET_MAX_TRIES {
        if function(lower) * function(upper) <= 0.0 {
            is_bracketed = true;
            break;
        }

        let width = upper - lower;

        lower = (lower - BRACKET_GROWTH * width).max(floor);
        upper += BRACKET_GROWTH * width;
    }

    ensure(is_bracketed)?;

    let lower_sign = sign(function(lower));

    for _ in 0..BISECTION_MAX_ITERATIONS {
        let middle = lower + (upper - lower) / 2.0;
        let value = function(middle);

        if value.abs() < SOLVER_TOLERANCE || upper - lower < SOLVER_TOLERANCE {
            return Ok(middle);
        }

        if sign(value) == lower_sign {
            lower = middle;
        } else {
            upper = middle;
        }
    }

    Err(FormulaError::Num)
}
