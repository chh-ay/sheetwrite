use super::super::almost_whole::almost_whole;
use super::super::functions::{require_arity, FuncAccumulator, FuncValue};
use super::super::lift::ValueArgs;
use super::super::math::excel_power_of;
use super::super::value::aggregate_number;
use super::arguments::{integer_arg, number_arg};
use super::{check_lone_errors, whole_steps};
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    CUMIPMT,
    CUMPRINC,
    DB,
    DDB,
    DOLLARDE,
    DOLLARFR,
    EFFECT,
    FVSCHEDULE,
    ISPMT,
    MIRR,
    NOMINAL,
    NPER,
    PDURATION,
    RRI,
    SLN,
    SYD,
    XIRR,
    XNPV,
}

/// Schedules, cash flows and dates are ranges or arrays. The functions that came from the Analysis
/// ToolPak refuse a range elsewhere.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::FVSCHEDULE | Function::XNPV => ValueArgs::at(&[0]).of_tool_pak(),
        Function::MIRR => ValueArgs::at(&[1, 2]),
        Function::XIRR => ValueArgs::at(&[2]).of_tool_pak(),
        Function::CUMIPMT
        | Function::CUMPRINC
        | Function::DOLLARDE
        | Function::DOLLARFR
        | Function::EFFECT
        | Function::NOMINAL => ValueArgs::ALL.of_tool_pak(),
        Function::DB
        | Function::DDB
        | Function::ISPMT
        | Function::NPER
        | Function::PDURATION
        | Function::RRI
        | Function::SLN
        | Function::SYD => ValueArgs::ALL,
    }
}

const DAYS_PER_YEAR: f64 = 365.0;
const MONTHS_PER_YEAR: f64 = 12.0;
const LAST_DATE_SERIAL: f64 = 2_958_465.0;
const XIRR_DEFAULT_GUESS: f64 = 0.1;
/// A sum below this share of its amounts is only rounding.
const XIRR_ROUNDING: f64 = 1e-13;
const XIRR_MAX_ITERATIONS: usize = 100;
const XIRR_TOLERANCE: f64 = 1e-8;
/// A rate is only shown when the right one lies at most this share of 1 + rate beside it.
const XIRR_ERROR_MAX: f64 = 1e-7;
const DB_RATE_PRECISION: f64 = 1000.0;

pub(crate) fn evaluate(function: Function, arguments: &FuncAccumulator) -> EvalResult {
    match calculate(function, arguments) {
        Ok(number) if number.is_finite() => Value::number(number),
        Ok(_) => Value::Error(FormulaError::Num),
        Err(error) => Value::Error(error),
    }
}

fn calculate(function: Function, arguments: &FuncAccumulator) -> FormulaResult<f64> {
    match function {
        Function::NPER => periods(arguments),
        Function::CUMIPMT | Function::CUMPRINC => {
            cumulative(arguments, function == Function::CUMIPMT)
        }
        Function::DB | Function::DDB => depreciation(arguments, function == Function::DB),
        Function::XNPV | Function::XIRR => dated_return(arguments, function == Function::XIRR),
        Function::MIRR => modified_return(arguments),
        Function::FVSCHEDULE => scheduled_value(arguments),
        Function::DOLLARDE | Function::DOLLARFR => {
            dollar_fraction(arguments, function == Function::DOLLARDE)
        }
        Function::ISPMT => interest_payment(arguments),
        Function::EFFECT | Function::NOMINAL => {
            annual_rate(arguments, function == Function::EFFECT)
        }
        Function::RRI => growth_rate(arguments),
        Function::PDURATION => growth_duration(arguments),
        Function::SLN => straight_line(arguments),
        Function::SYD => sum_of_years(arguments),
    }
}

fn interest_payment(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 4, 4)?;
    let rate = number_arg(arguments, 0, None)?;
    let period = number_arg(arguments, 1, None)?;
    let periods = number_arg(arguments, 2, None)?;
    let present = number_arg(arguments, 3, None)?;
    if periods == 0.0 {
        return Err(FormulaError::DivZero);
    }
    // In this order, numbers that are too large give #NUM! where they do in
    // Excel 16.0.20625.
    Ok(present * (period - periods) * rate / periods)
}

fn annual_rate(arguments: &FuncAccumulator, is_effect: bool) -> FormulaResult<f64> {
    require_arity(arguments, 2, 2)?;
    let rate = number_arg(arguments, 0, None)?;
    let whole_periods = integer_arg(arguments, 1, None)?;
    if rate <= 0.0 || whole_periods < 1 {
        return Err(FormulaError::Num);
    }
    let periods = whole_periods as f64;
    // Through `1 + rate / periods`, so a great many periods lose digits, as in
    // Excel 16.0.20625: `EFFECT(0.05,1E+15)` is 0.
    Ok(if is_effect {
        excel_power_of(1.0 + rate / periods, periods) - 1.0
    } else {
        (excel_power_of(1.0 + rate, 1.0 / periods) - 1.0) * periods
    })
}

fn growth_rate(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 3, 3)?;
    let periods = number_arg(arguments, 0, None)?;
    let present = number_arg(arguments, 1, None)?;
    let future = number_arg(arguments, 2, None)?;
    if periods <= 0.0 || present == 0.0 || future / present < 0.0 {
        return Err(FormulaError::Num);
    }
    Ok(((future / present).ln() / periods).exp_m1())
}

fn growth_duration(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 3, 3)?;
    let rate = number_arg(arguments, 0, None)?;
    let present = number_arg(arguments, 1, None)?;
    let future = number_arg(arguments, 2, None)?;
    if rate <= 0.0 || present <= 0.0 || future <= 0.0 {
        return Err(FormulaError::Num);
    }
    Ok((future.ln() - present.ln()) / rate.ln_1p())
}

fn straight_line(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 3, 3)?;
    let cost = number_arg(arguments, 0, None)?;
    let salvage = number_arg(arguments, 1, None)?;
    let life = number_arg(arguments, 2, None)?;
    if life == 0.0 {
        return Err(FormulaError::DivZero);
    }
    Ok((cost - salvage) / life)
}

fn sum_of_years(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 4, 4)?;
    let cost = number_arg(arguments, 0, None)?;
    let salvage = number_arg(arguments, 1, None)?;
    let life = number_arg(arguments, 2, None)?;
    let period = number_arg(arguments, 3, None)?;
    if salvage < 0.0 || life <= 0.0 || period <= 0.0 || period > life {
        return Err(FormulaError::Num);
    }
    Ok((cost - salvage) * (life - period + 1.0) * 2.0 / (life * (life + 1.0)))
}

fn periods(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 3, 5)?;
    let rate = number_arg(arguments, 0, None)?;
    let payment = number_arg(arguments, 1, None)?;
    let present = number_arg(arguments, 2, None)?;
    let future = number_arg(arguments, 3, Some(0.0))?;
    let timing = if number_arg(arguments, 4, Some(0.0))? == 0.0 {
        0.0
    } else {
        1.0
    };
    if rate == 0.0 {
        if payment == 0.0 {
            return Err(FormulaError::DivZero);
        }
        return Ok(-(present + future) / payment);
    }
    if rate <= -1.0 {
        return Err(FormulaError::Num);
    }
    let annuity = payment * (1.0 + rate * timing) / rate;
    let denominator = present + annuity;
    if denominator == 0.0 {
        return Err(FormulaError::Num);
    }
    let ratio = (annuity - future) / denominator;
    if ratio <= 0.0 {
        return Err(FormulaError::Num);
    }
    Ok(ratio.ln() / rate.ln_1p())
}

/// A start between two payments counts from the later one, an end from the earlier one, and a loan
/// may run for a fraction of a period (verified in Excel 16.0.20625). The principal is summed in
/// closed form: the difference of two balances would lose it at a high rate, where the first
/// payments repay almost nothing.
fn cumulative(arguments: &FuncAccumulator, is_interest: bool) -> FormulaResult<f64> {
    require_arity(arguments, 6, 6)?;
    let rate = number_arg(arguments, 0, None)?;
    let periods = number_arg(arguments, 1, None)?;
    let present = number_arg(arguments, 2, None)?;
    let from = number_arg(arguments, 3, None)?;
    let end = number_arg(arguments, 4, None)?.trunc();
    let timing = number_arg(arguments, 5, None)?;
    if rate <= 0.0
        || periods <= 0.0
        || present <= 0.0
        || from < 1.0
        || end < from.ceil()
        || end > periods
        || (timing != 0.0 && timing != 1.0)
        // Two periods at such a rate overflow in Excel too.
        || rate.powi(2).is_infinite()
    {
        return Err(FormulaError::Num);
    }

    let start = from.ceil();
    let log_growth = rate.ln_1p();
    let first_payment_discount = 1.0 + rate * timing;
    let count = end - start + 1.0;
    // Negative exponents: a power of a high rate would overflow.
    let whole_loan = (-periods * log_growth).exp_m1();
    let payment = present * rate / whole_loan / first_payment_discount;
    // A payment at the start of the first period carries no interest.
    if timing == 1.0 && end == 1.0 {
        return Ok(if is_interest { 0.0 } else { payment });
    }

    let repaid = (-count * log_growth).exp_m1() / whole_loan;
    let mut principal = -present * repaid * ((end - periods) * log_growth).exp();
    if timing == 1.0 && start == 1.0 {
        principal -= present * rate;
    }
    principal /= first_payment_discount;

    Ok(if is_interest {
        payment * count - principal
    } else {
        principal
    })
}

fn depreciation(arguments: &FuncAccumulator, is_fixed: bool) -> FormulaResult<f64> {
    require_arity(arguments, 4, 5)?;
    let cost = number_arg(arguments, 0, None)?;
    let salvage = number_arg(arguments, 1, None)?;
    let life = number_arg(arguments, 2, None)?;
    let period = number_arg(arguments, 3, None)?;
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period <= 0.0 {
        return Err(FormulaError::Num);
    }
    if is_fixed {
        let month = almost_whole(number_arg(arguments, 4, Some(MONTHS_PER_YEAR))?);
        // A period below 1 is the first one.
        let whole_period = period.trunc();
        let is_rest_of_first_year = whole_period > life;
        if month < 1.0
            || month > MONTHS_PER_YEAR
            // Excel 16.0.20625 counts the part of a year as one more period, up
            // to 2,147,483,647 and one.
            || (month < MONTHS_PER_YEAR && life > f64::from(i32::MAX))
            || whole_period > life + if month < MONTHS_PER_YEAR { 1.0 } else { 0.0 }
        {
            return Err(FormulaError::Num);
        }
        if cost == 0.0 {
            return Ok(0.0);
        }
        let rate = ((1.0 - (salvage / cost).powf(1.0 / life)) * DB_RATE_PRECISION).round()
            / DB_RATE_PRECISION;
        let mut depreciation = cost * rate * (month / MONTHS_PER_YEAR);
        let mut value = cost;
        // The months left over follow a whole period, even for a life below 1.
        let last_step = if is_rest_of_first_year {
            whole_period.max(2.0)
        } else {
            whole_period
        };
        for _ in 0..whole_steps(2.0, last_step) {
            value -= depreciation;
            depreciation = value * rate;
            // At the latest after some 750,000 periods, as a rate is 0 or at
            // least 0.001.
            if depreciation == 0.0 {
                break;
            }
        }
        Ok(if is_rest_of_first_year {
            depreciation * (MONTHS_PER_YEAR - month) / MONTHS_PER_YEAR
        } else {
            depreciation
        })
    } else {
        let factor = number_arg(arguments, 4, Some(2.0))?;
        if factor <= 0.0 || period > life || (cost / life * factor).is_infinite() {
            return Err(FormulaError::Num);
        }
        if cost <= salvage {
            return Ok(0.0);
        }
        let rate = (factor / life).min(1.0);
        let previous = if rate == 1.0 {
            if period <= 1.0 {
                cost
            } else {
                0.0
            }
        } else {
            cost * excel_power_of(1.0 - rate, (period - 1.0).max(0.0))
        };
        Ok((previous * rate).min(previous - salvage).max(0.0))
    }
}

/// DOLLARDE and DOLLARFR(dollar, fraction). The fraction is truncated. A
/// truncated fraction below 0 is `#NUM!`, and one of 0 is `#DIV/0!`. The
/// fractional part is read and written as digits over the next power of 10
/// at or above the fraction, so 1.02 with fraction 16 means 1 and 2/16.
fn dollar_fraction(arguments: &FuncAccumulator, is_decimal: bool) -> FormulaResult<f64> {
    require_arity(arguments, 2, 2)?;
    let dollar = number_arg(arguments, 0, None)?;
    let fraction = number_arg(arguments, 1, None)?.trunc();
    if fraction < 0.0 {
        return Err(FormulaError::Num);
    }
    if fraction == 0.0 {
        return Err(FormulaError::DivZero);
    }
    let whole = dollar.trunc();
    let part = dollar - whole;
    let digits = 10f64.powf(fraction.log10().ceil());
    Ok(if is_decimal {
        whole + part * digits / fraction
    } else {
        whole + part * fraction / digits
    })
}

fn scheduled_value(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 2, 2)?;
    let mut future = number_arg(arguments, 0, None)?;
    for entry in arguments.arg(1).unwrap_or_default() {
        match &entry.value {
            Value::Number(rate) => future *= 1.0 + rate,
            Value::Blank => (),
            Value::Error(error) => return Err(*error),
            Value::Text(_) | Value::Bool(_) => return Err(FormulaError::Value),
        }
    }
    Ok(future)
}

fn modified_return(arguments: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(arguments, 3, 3)?;
    let cash_flows = arguments.arg(0).unwrap_or_default();
    let finance_rate = number_arg(arguments, 1, None)?;
    let reinvest_rate = number_arg(arguments, 2, None)?;
    if finance_rate <= -1.0 || reinvest_rate <= -1.0 {
        return Err(FormulaError::Num);
    }
    let mut cash_count = 0usize;
    let mut discount = 1.0;
    let mut negative_present = 0.0;
    let mut positive_future = 0.0;
    for entry in cash_flows {
        let Some(cash) = aggregate_number(&entry.value, entry.from_range)? else {
            continue;
        };
        if cash < 0.0 {
            negative_present += cash / discount;
        }
        positive_future = positive_future * (1.0 + reinvest_rate) + cash.max(0.0);
        discount *= 1.0 + finance_rate;
        cash_count += 1;
    }
    if discount.is_infinite() {
        return Err(FormulaError::Num);
    }
    if cash_count < 2 || negative_present == 0.0 || positive_future == 0.0 {
        return Err(FormulaError::DivZero);
    }
    let last_period = (cash_count - 1) as f64;
    Ok((-positive_future / negative_present).powf(1.0 / last_period) - 1.0)
}

const fn list_number(entry: &FuncValue) -> FormulaResult<f64> {
    match &entry.value {
        Value::Number(number) if number.is_finite() => Ok(*number),
        Value::Blank => Ok(0.0),
        Value::Error(error) => Err(*error),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) => Err(FormulaError::Value),
    }
}

fn dated_return(arguments: &FuncAccumulator, is_internal: bool) -> FormulaResult<f64> {
    require_arity(arguments, if is_internal { 2 } else { 3 }, 3)?;
    check_lone_errors(arguments)?;
    let cash_index = if is_internal { 0 } else { 1 };
    let cash_flows = arguments.arg(cash_index).unwrap_or_default();
    let dates = arguments.arg(cash_index + 1).unwrap_or_default();
    if cash_flows.is_empty() || cash_flows.len() != dates.len() {
        return Err(FormulaError::Num);
    }
    let first_date = list_number(&dates[0])?.trunc();
    let mut summary = CashSummary::EMPTY;
    let mut last_date = first_date;
    let mut starts_first = true;
    for (cash_cell, date_cell) in cash_flows.iter().zip(dates) {
        let cash = list_number(cash_cell)?;
        let date = list_number(date_cell)?.trunc();
        if !(0.0..=LAST_DATE_SERIAL).contains(&date) {
            return Err(FormulaError::Value);
        }
        if date < first_date {
            // XIRR takes dates before the first one, XNPV does not.
            if !is_internal {
                return Err(FormulaError::Num);
            }
            starts_first = false;
        }
        summary.add(cash, date);
        last_date = last_date.max(date);
    }
    let rate = number_arg(
        arguments,
        if is_internal { 2 } else { 0 },
        is_internal.then_some(XIRR_DEFAULT_GUESS),
    )?;
    // XNPV's rate must be positive: a rate of 0 or below is #NUM! (verified
    // in Excel 16.0.20625). XIRR's guess only has to stay above -1.
    if rate <= -1.0 || (!is_internal && rate <= 0.0) {
        return Err(FormulaError::Num);
    }
    let date_count = (last_date - first_date) as usize + 1;
    // Cache one power per day of the date span only when the span is dense, with at least
    // two cash flows per day. Otherwise one power per cash flow costs less.
    let is_dense = starts_first && date_count <= cash_flows.len().div_euclid(2);
    let mut cached_powers = is_dense.then(|| {
        let years = (0..date_count)
            .map(|days| days as f64 / DAYS_PER_YEAR)
            .collect::<Vec<_>>();
        (years, vec![0.0; date_count])
    });
    let flows = DatedFlows {
        cash_flows,
        dates,
        first_date,
    };
    let mut discount = |rate| match &mut cached_powers {
        Some((years, powers)) => discounted_cached(flows, years, powers, rate),
        None => discounted(flows, rate),
    };
    if !is_internal {
        let longest = (last_date - first_date) / DAYS_PER_YEAR;
        if (1.0 + rate).powf(longest).is_infinite() {
            return Err(FormulaError::Num);
        }
        return Ok(discount(rate).present);
    }
    // Dates before the first one are fine as long as one follows it.
    if last_date == first_date {
        return Err(FormulaError::Num);
    }
    summary.internal_rate(rate, discount)
}

/// What XIRR's search has to know of the amounts.
struct CashSummary {
    received: DateSpan,
    paid: DateSpan,
    is_first_paid: bool,
    total: f64,
    /// The sum of the amounts without their signs.
    scale: f64,
}

impl CashSummary {
    const EMPTY: Self = Self {
        received: DateSpan::EMPTY,
        paid: DateSpan::EMPTY,
        is_first_paid: false,
        total: 0.0,
        scale: 0.0,
    };

    fn add(&mut self, cash: f64, date: f64) {
        if cash == 0.0 {
            return;
        }
        if self.received.is_empty() && self.paid.is_empty() {
            self.is_first_paid = cash < 0.0;
        }
        let span = if cash < 0.0 {
            &mut self.paid
        } else {
            &mut self.received
        };
        span.include(date);
        self.total += cash;
        self.scale += cash.abs();
    }

    fn internal_rate(
        &self,
        guess: f64,
        mut discount: impl FnMut(f64) -> DatedValue,
    ) -> FormulaResult<f64> {
        if self.received.is_empty() || self.paid.is_empty() {
            return Err(FormulaError::Num);
        }
        // The first amount counts as a payment, so a series with all signs turned has the same
        // rate.
        let sign = if self.is_first_paid { 1.0 } else { -1.0 };
        let gain = if self.total.abs() > XIRR_ROUNDING * self.scale {
            sign * self.total
        } else {
            0.0
        };
        // Excel refuses these guesses, also when only one rate fits.
        if (gain > 0.0 && guess < 0.0) || (gain < 0.0 && guess >= 1.0) {
            return Err(FormulaError::Num);
        }
        if self.paid.ends_before(self.received) || self.received.ends_before(self.paid) {
            return internal_rate(guess, self.scale, discount);
        }
        rate_between_places(gain, guess, self.scale, |place| {
            let value = discount(place);
            DatedValue {
                present: sign * value.present,
                derivative: sign * value.derivative,
                scale: value.scale,
            }
        })
    }
}

/// The dates of the payments, or of what comes back.
#[derive(Clone, Copy)]
struct DateSpan {
    first: f64,
    last: f64,
}

impl DateSpan {
    const EMPTY: Self = Self {
        first: f64::INFINITY,
        last: f64::NEG_INFINITY,
    };

    const fn include(&mut self, date: f64) {
        self.first = self.first.min(date);
        self.last = self.last.max(date);
    }

    const fn is_empty(self) -> bool {
        self.first > self.last
    }

    const fn ends_before(self, other: Self) -> bool {
        self.last <= other.first
    }
}

/// When payments come after money has come back, several rates can fit. Excel looks at one place
/// after the other until the present value changes its sign, and then halves the interval between
/// the last two. After a gain or a total of 0, the places are the guess, twice the guess and so
/// on. After a loss, they are minus the guess, and from there always halfway to -100%. So
/// `XIRR({-100,250,-140},…)` is 65%, not -15%, and a loss is #NUM! when both of its rates lie
/// between the same two places.
fn rate_between_places(
    gain: f64,
    guess: f64,
    cash_scale: f64,
    mut discount: impl FnMut(f64) -> DatedValue,
) -> FormulaResult<f64> {
    /// The interval that Newton's method starts from, as a share of 1 + rate. So it ends at the
    /// rate inside also after a guess such as 45000, a date passed by mistake.
    const INTERVAL_MAX: f64 = 1e-9;
    /// A guess of 1E300 takes 1,027.
    const HALVINGS_MAX: usize = 1_100;
    const NEWTON_STEPS: usize = 3;

    let starts_above_zero = gain >= 0.0;
    let mut before = 0.0;
    let mut after = if !starts_above_zero {
        -guess.abs()
    } else if guess == 0.0 {
        XIRR_DEFAULT_GUESS
    } else {
        guess.abs()
    };
    while discount(after).is_above_zero()? == starts_above_zero {
        before = after;
        after = if starts_above_zero {
            after * 2.0
        } else {
            (after - 1.0) / 2.0
        };
        if after <= -1.0 || after.is_infinite() {
            return Err(FormulaError::Num);
        }
    }

    for _ in 0..HALVINGS_MAX {
        // Two places next to -100% can't get closer to each other than their last digit.
        let width_max = (INTERVAL_MAX * (1.0 + before.min(after))).max(f64::EPSILON);
        if (after - before).abs() <= width_max {
            break;
        }

        let middle = f64::midpoint(before, after);
        if discount(middle).is_above_zero()? == starts_above_zero {
            before = middle;
        } else {
            after = middle;
        }
    }

    let interval = before.min(after)..=before.max(after);
    let mut rate = f64::midpoint(before, after);
    for _ in 0..NEWTON_STEPS {
        let value = discount(rate);
        let next = rate - value.present / value.derivative;
        if !interval.contains(&next) {
            break;
        }
        rate = next;
    }
    // Close to -100%, the last digit of the rate moves the value a lot, and Excel gives up. It
    // still has a rate where that digit is worth 8.4E-10 of the amounts, and none at 1.7E-7.
    let value = discount(rate);
    let last_digit = value.derivative.abs() * (f64::EPSILON / 2.0);
    if last_digit > XIRR_TOLERANCE * cash_scale || !value.is_zero_at(rate) {
        return Err(FormulaError::Num);
    }
    Ok(rate)
}

/// Newton's method over `discount`, which gives the present value at a rate and its derivative.
fn internal_rate(
    guess: f64,
    cash_scale: f64,
    mut discount: impl FnMut(f64) -> DatedValue,
) -> FormulaResult<f64> {
    let mut rate = guess;
    for _ in 0..XIRR_MAX_ITERATIONS {
        let DatedValue {
            present,
            derivative,
            ..
        } = discount(rate);
        if !present.is_finite() || !derivative.is_finite() || derivative == 0.0 {
            return Err(FormulaError::Num);
        }
        let mut next = rate - present / derivative;
        if !next.is_finite() {
            return Err(FormulaError::Num);
        }
        // A step past the lowest rate goes halfway to it instead, so a guess
        // far above the rate still finds it.
        if next <= -1.0 {
            next = (rate - 1.0) / 2.0;
        }
        if (next - rate).abs() <= XIRR_TOLERANCE * (1.0 + next.abs())
            && present.abs() <= XIRR_TOLERANCE * cash_scale
            && discount(next).is_zero_at(next)
        {
            return Ok(next);
        }
        rate = next;
    }
    Err(FormulaError::Num)
}

/// The present value at a rate, how it changes with the rate, and the sum of its amounts without
/// their signs.
#[derive(Default)]
struct DatedValue {
    present: f64,
    derivative: f64,
    scale: f64,
}

impl DatedValue {
    /// Whether the value is above 0 by more than rounding.
    fn is_above_zero(&self) -> FormulaResult<bool> {
        if self.present.is_finite() {
            Ok(self.present > XIRR_ROUNDING * self.scale)
        } else {
            Err(FormulaError::Num)
        }
    }

    /// Whether the payments have this rate: however a search ends, no other one gets out. Where
    /// the value only touches 0, it has to be 0 apart from rounding.
    fn is_zero_at(&self, rate: f64) -> bool {
        let present = self.present.abs();
        present <= XIRR_ERROR_MAX * (1.0 + rate) * self.derivative.abs()
            || present <= XIRR_ROUNDING * self.scale
    }

    fn add(&mut self, discounted_cash: f64, years: f64, rate: f64) {
        self.present += discounted_cash;
        self.derivative -= years * discounted_cash / (1.0 + rate);
        self.scale += discounted_cash.abs();
    }
}

#[derive(Clone, Copy)]
struct DatedFlows<'a> {
    cash_flows: &'a [FuncValue],
    dates: &'a [FuncValue],
    first_date: f64,
}

fn discounted(flows: DatedFlows<'_>, rate: f64) -> DatedValue {
    let DatedFlows {
        cash_flows,
        dates,
        first_date,
    } = flows;
    let mut value = DatedValue::default();
    for (cash_cell, date_cell) in cash_flows.iter().zip(dates) {
        // `dated_return` checked both slices with `list_number`: only numbers and blanks
        // remain, and a blank counts as 0.
        let cash = match &cash_cell.value {
            Value::Number(number) => *number,
            Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0.0,
        };
        let date = match &date_cell.value {
            Value::Number(number) => number.trunc(),
            Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0.0,
        };
        let years = (date - first_date) / DAYS_PER_YEAR;
        value.add(cash / (1.0 + rate).powf(years), years, rate);
    }
    value
}

fn discounted_cached(
    flows: DatedFlows<'_>,
    years: &[f64],
    powers: &mut [f64],
    rate: f64,
) -> DatedValue {
    let DatedFlows {
        cash_flows,
        dates,
        first_date,
    } = flows;
    // Repeated dates share a power, but cash flows retain their original summation order.
    for (power, &year) in powers.iter_mut().zip(years) {
        *power = (1.0 + rate).powf(year);
    }
    let mut value = DatedValue::default();
    for (cash_cell, date_cell) in cash_flows.iter().zip(dates) {
        let cash = match &cash_cell.value {
            Value::Number(number) => *number,
            Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0.0,
        };
        let date = match &date_cell.value {
            Value::Number(number) => number.trunc(),
            Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0.0,
        };
        let year_index = (date - first_date) as usize;
        value.add(cash / powers[year_index], years[year_index], rate);
    }
    value
}
