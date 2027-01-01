use crate::calc::Func;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value, MAX_FUNCTION_ARGS};

use super::functions::{number_arg, require_arity, FuncAccumulator, FuncValue};
use super::math::excel_power_of;
use super::value::aggregate_number;

/// The search of RATE and IRR, verified in Excel 16.0.20625: below which step
/// of the rate and which remaining value it stops.
const SECANT_LAST_STEP: f64 = 1e-7;
const SECANT_LAST_VALUE: f64 = 1e-7;
/// A place is a rate when the remaining value is at most this share of the
/// amounts, so their size doesn't matter. The value of millions may never come
/// below [`SECANT_LAST_VALUE`], as its last digits are worth more.
const SECANT_ROUNDING: f64 = 1e-9;
/// A rate is only shown when the right one lies at most this share of 1 + rate beside it.
const RATE_ERROR_MAX: f64 = 1e-7;
/// A value below this share of its terms is only rounding.
const VALUE_ROUNDING: f64 = 1e-13;
/// From here on, a value counts as an overflow. Excel searches on with a value
/// of 2.1E+306 and refuses one of 8E+306.
const SECANT_OVERFLOW: f64 = 5e306;
/// Excel finds rates after 200 steps and gives up on one that takes 210. Where
/// between them the limit lies isn't recorded.
const SECANT_STEPS: usize = 200;
/// How far RATE's second rate lies below the guess.
const RATE_SECOND_GUESS: f64 = -0.001;
/// IRR searches the discount factor, 1 / (1 + rate), and its second place lies
/// this far from the first.
const IRR_FIRST_STEP: f64 = 0.001;
/// The factor from which IRR searches again when the guess leads to no rate.
/// The recorded results allow 1.0975 to 1.105.
const IRR_SECOND_START: f64 = 1.1;
/// The search can also end at -100%, which is a zero of the balance but no
/// rate. Excel accepts -0.9999987 and refuses -0.9999995.
const RATE_ABOVE_MINUS_ONE: f64 = 1e-6;

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
)]
pub(super) fn apply(func: Func, values: &FuncAccumulator) -> Option<EvalResult> {
    let result = match func {
        Func::Pv => pv(values),
        Func::Fv => fv(values),
        Func::Pmt => pmt(values),
        Func::Npv => npv(values),
        Func::Irr => irr(values),
        Func::Rate => rate(values),
        Func::Ipmt => ipmt(values),
        Func::Ppmt => ppmt(values),
        _ => return None,
    };
    Some(result.map_or_else(Value::Error, Value::number))
}

fn pv(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 5)?;
    let rate = number_arg(values, 0, None)?;
    let periods = number_arg(values, 1, None)?;
    let payment = number_arg(values, 2, None)?;
    let future_value = number_arg(values, 3, Some(0.0))?;
    let timing = payment_timing(values, 4)?;
    pv_value(rate, periods, payment, future_value, timing)
}

fn fv(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 5)?;
    let rate = number_arg(values, 0, None)?;
    let periods = number_arg(values, 1, None)?;
    let payment = number_arg(values, 2, None)?;
    let present_value = number_arg(values, 3, Some(0.0))?;
    let timing = payment_timing(values, 4)?;
    fv_value(rate, periods, payment, present_value, timing)
}

fn pmt(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 5)?;
    pmt_value(Loan::read(number_arg(values, 0, None)?, values, 1)?)
}

fn npv(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, MAX_FUNCTION_ARGS)?;
    let rate = number_arg(values, 0, None)?;
    let base = 1.0 + rate;
    let mut discount = base;
    let mut sum = 0.0;
    let mut compensation = 0.0;

    for entry in values.entries_from_arg(1) {
        let Some(cashflow) = cashflow_number(entry)? else {
            continue;
        };
        if discount == 0.0 {
            return Err(FormulaError::DivZero);
        }
        let contribution = cashflow / discount;
        if !contribution.is_finite() {
            return Err(FormulaError::Num);
        }
        let adjusted = contribution - compensation;
        let next = sum + adjusted;
        if !next.is_finite() {
            return Err(FormulaError::Num);
        }
        compensation = (next - sum) - adjusted;
        sum = next;
        discount *= base;
        if discount.is_nan() {
            return Err(FormulaError::Num);
        }
    }
    Ok(sum)
}

fn irr(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 2)?;
    let entries = values.arg(0).ok_or(FormulaError::Value)?;
    // The search reads the cashflows at each of its places, so each entry is
    // read as a number once and every place is only multiply-adds.
    let mut cashflows = Vec::with_capacity(entries.len());
    let mut has_positive = false;
    let mut has_negative = false;
    for entry in entries {
        if let Some(cashflow) = cashflow_number(entry)? {
            has_positive |= cashflow > 0.0;
            has_negative |= cashflow < 0.0;
            cashflows.push(cashflow);
        }
    }
    if !has_positive || !has_negative {
        return Err(FormulaError::Num);
    }

    let guess = number_arg(values, 1, Some(0.1))?;
    if guess <= -1.0 {
        return Err(FormulaError::Value);
    }
    // With several right rates, the search decides which one Excel shows:
    // `IRR({-1000,3600,-4310,1716},0.145)` is 10%, and with 0.147 it is 30%.
    // After a heavy loss, both searches can miss the rate, and Excel shows
    // `#NUM!`, as for `IRR({-2753,-351,119})`.
    let factor = 1.0 / (1.0 + guess);
    let from_guess = find_internal_rate(&cashflows, factor, factor + IRR_FIRST_STEP);
    if from_guess.is_ok() {
        return from_guess;
    }
    // After an overflow, Excel often shows `#DIV/0!`, but not always, and the recorded results show
    // no rule. So the second search runs then, too, and a rate that it finds is right.
    let second = IRR_SECOND_START - IRR_FIRST_STEP;
    find_internal_rate(&cashflows, IRR_SECOND_START, second).or(from_guess)
}

/// The rate that the search finds from two discount factors.
fn find_internal_rate(cashflows: &[f64], first: f64, second: f64) -> FormulaResult<f64> {
    let search = Secant {
        first,
        second,
        scale: cashflows.iter().map(|cashflow| cashflow.abs()).sum(),
        is_last_step: |before, factor| {
            let growth = 1.0 / factor;
            before > 0.0
                && factor > 0.0
                && (growth - 1.0 / before).abs() < SECANT_LAST_STEP * growth.max(1.0)
        },
        growth_at: |factor| factor,
    };
    let value_of = |factor: f64, cash: fn(f64) -> f64| {
        cashflows
            .iter()
            .rev()
            .fold(0.0, |value, &cashflow| value * factor + cash(cashflow))
    };
    let factor = search.root(
        |factor| value_of(factor, |cashflow| cashflow),
        |factor| value_of(factor, f64::abs),
    )?;
    Ok(1.0 / factor - 1.0)
}

fn rate(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 6)?;
    let terms = RateTerms {
        periods: number_arg(values, 0, None)?,
        payment: number_arg(values, 1, None)?,
        present_value: number_arg(values, 2, None)?,
        future_value: number_arg(values, 3, Some(0.0))?,
        timing: payment_timing(values, 4)?,
    };
    let guess = number_arg(values, 5, Some(0.1))?;
    if guess <= -1.0 {
        return Err(FormulaError::Value);
    }
    find_rate(terms, guess)
}

fn find_rate(terms: RateTerms, guess: f64) -> FormulaResult<f64> {
    let search = Secant {
        first: guess,
        second: guess + RATE_SECOND_GUESS,
        scale: terms.size(),
        is_last_step: |before, rate| (rate - before).abs() < SECANT_LAST_STEP,
        growth_at: |rate| 1.0 + rate,
    };
    search
        .root(
            |rate| terms.future_balance(rate),
            |rate| {
                // The rate of money that never comes back is -100%, and Excel stops close to it.
                if terms.has_both_signs() {
                    terms.without_signs().future_balance(rate)
                } else {
                    terms.size()
                }
            },
        )
        .ok()
        .filter(|rate| 1.0 + rate > RATE_ABOVE_MINUS_ONE)
        .ok_or(FormulaError::Num)
}

/// Excel's own search, the secant method, so that a result has its last digits
/// and there is none where Excel finds none.
struct Secant {
    first: f64,
    second: f64,
    /// The size of the amounts, which [`SECANT_ROUNDING`] is a share of.
    scale: f64,
    /// Whether the step between two places is short enough to end with.
    is_last_step: fn(f64, f64) -> bool,
    /// The growth in one period at a place, or its inverse, which [`RATE_ERROR_MAX`] is a share of.
    growth_at: fn(f64) -> f64,
}

impl Secant {
    /// The place where `value_at` is 0. Without one, `#DIV/0!` after an overflow, otherwise `#NUM!`.
    /// `size_at` adds up the same terms without their signs.
    fn root(
        &self,
        value_at: impl Fn(f64) -> f64,
        size_at: impl Fn(f64) -> f64,
    ) -> FormulaResult<f64> {
        // However the search ends, no other place gets out.
        let is_root = |&place: &f64| {
            let value = value_at(place);
            let beside = value_at(place + RATE_ERROR_MAX * (self.growth_at)(place));
            value.abs() <= (beside - value).abs() || value.abs() <= VALUE_ROUNDING * size_at(place)
        };
        let mut before = self.first;
        let mut place = self.second;
        let mut value_before = value_at(before);
        let mut value = value_at(place);
        let mut found = None;
        for _ in 0..SECANT_STEPS {
            if value.abs() >= SECANT_OVERFLOW {
                return found.filter(is_root).ok_or(FormulaError::DivZero);
            }
            let next = place - value * (place - before) / (value - value_before);
            // After two equal values.
            if !next.is_finite() {
                break;
            }
            before = place;
            value_before = value;
            place = next;
            value = value_at(place);
            if !(self.is_last_step)(before, place) {
                continue;
            }
            if value.abs() > SECANT_ROUNDING * self.scale {
                continue;
            }
            if value.abs() < SECANT_LAST_VALUE && is_root(&place) {
                return Ok(place);
            }
            found = Some(place);
        }
        found.filter(is_root).ok_or(FormulaError::Num)
    }
}

fn ipmt(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    let (loan, period) = loan_and_period(values)?;
    let Loan {
        rate,
        periods,
        future_value,
        timing,
        ..
    } = loan;
    let payment = pmt_value(loan)?;
    if rate == 0.0 || (timing && period == 1.0) {
        return Ok(0.0);
    }

    // The interest on what is still owed: the present value of the payments
    // left.
    let left = Discount::new(rate, periods - period + 1.0);
    let timing_factor = timing_factor(rate, timing);
    finite(
        (future_value * left.factor + payment * timing_factor * left.annuity) * rate
            / timing_factor,
    )
}

fn ppmt(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    let (loan, period) = loan_and_period(values)?;
    let Loan {
        rate,
        periods,
        present_value,
        future_value,
        timing,
    } = loan;
    // A first payment at the start of the loan has no interest in it.
    if rate == 0.0 || (timing && period == 1.0) {
        return pmt_value(loan);
    }

    // The principal grows by the rate from payment to payment, so it isn't the
    // small difference of a payment and its interest.
    let earlier = if timing { period - 2.0 } else { period - 1.0 };
    let whole_loan = -(-periods * rate.ln_1p()).exp_m1();
    let share = rate * ((earlier - periods) * rate.ln_1p()).exp() / whole_loan;
    finite(-(present_value + future_value) * share)
}

fn loan_and_period(values: &FuncAccumulator) -> FormulaResult<(Loan, f64)> {
    require_arity(values, 4, 6)?;
    let rate = number_arg(values, 0, None)?;
    let period = number_arg(values, 1, None)?;
    let loan = Loan::read(rate, values, 2)?;
    // A loan of half a period has a first payment too.
    if period < 1.0 || loan.periods <= 0.0 || period - 1.0 >= loan.periods {
        return Err(FormulaError::Num);
    }
    Ok((loan, period))
}

#[derive(Clone, Copy)]
struct Loan {
    rate: f64,
    periods: f64,
    present_value: f64,
    future_value: f64,
    timing: bool,
}

impl Loan {
    /// Reads the arguments from `periods` on in argument order, so the first error among them is
    /// the result.
    fn read(rate: f64, values: &FuncAccumulator, periods: usize) -> Result<Self, FormulaError> {
        Ok(Self {
            rate,
            periods: number_arg(values, periods, None)?,
            present_value: number_arg(values, periods + 1, None)?,
            future_value: number_arg(values, periods + 2, Some(0.0))?,
            timing: payment_timing(values, periods + 3)?,
        })
    }
}

#[derive(Clone, Copy)]
struct RateTerms {
    periods: f64,
    payment: f64,
    present_value: f64,
    future_value: f64,
    timing: bool,
}

impl RateTerms {
    /// What is left after the last payment, which is 0 at the rate. RATE's last
    /// digits come from these very steps.
    fn future_balance(self, rate: f64) -> f64 {
        if rate == 0.0 {
            return self.present_value + self.payment * self.periods + self.future_value;
        }
        let growth = excel_power_of(1.0 + rate, self.periods);
        self.present_value * growth
            + self.payment * timing_factor(rate, self.timing) * ((growth - 1.0) / rate)
            + self.future_value
    }

    fn size(self) -> f64 {
        self.present_value.abs() + (self.payment * self.periods).abs() + self.future_value.abs()
    }

    /// Whether money is paid and comes back. A product of two amounts could become 0 by itself.
    fn has_both_signs(self) -> bool {
        let amounts = [self.payment, self.present_value, self.future_value];
        amounts.iter().any(|&amount| amount > 0.0) && amounts.iter().any(|&amount| amount < 0.0)
    }

    const fn without_signs(self) -> Self {
        Self {
            payment: self.payment.abs(),
            present_value: self.present_value.abs(),
            future_value: self.future_value.abs(),
            ..self
        }
    }
}

fn payment_timing(values: &FuncAccumulator, index: usize) -> Result<bool, FormulaError> {
    Ok(number_arg(values, index, Some(0.0))? != 0.0)
}

/// What a payment at the start of its period is worth at the end of it.
fn timing_factor(rate: f64, timing: bool) -> f64 {
    if timing {
        1.0 + rate
    } else {
        1.0
    }
}

struct PeriodicTerms {
    growth: f64,
    /// The future value of one payment per period: `(growth - 1) / rate`,
    /// or `periods` at a zero rate.
    annuity: f64,
}

/// Through `1 + rate`, as Excel does it (verified in Excel 16.0.20625). A rate
/// that disappears beside the 1 leaves no growth and no payments:
/// `PV(1E-300,10,-100,50)` is -50.
fn periodic_terms(rate: f64, periods: f64) -> FormulaResult<PeriodicTerms> {
    if rate == 0.0 {
        return Ok(PeriodicTerms {
            growth: 1.0,
            annuity: periods,
        });
    }

    let base = 1.0 + rate;
    let growth = if base == 0.0 {
        // Excel has no zero to the power of zero.
        if periods <= 0.0 {
            return Err(FormulaError::Num);
        }
        0.0
    } else {
        excel_power_of(base, periods)
    };
    let annuity = (growth - 1.0) / rate;
    if growth.is_finite() && annuity.is_finite() {
        Ok(PeriodicTerms { growth, annuity })
    } else {
        Err(FormulaError::Num)
    }
}

/// What the end of `periods` at `rate`, which is above -1 and not 0, is worth
/// at their start. PMT, IPMT and PPMT keep the digits of a small rate, which PV
/// and FV lose.
struct Discount {
    /// `(1 + rate)^-periods`.
    factor: f64,
    annuity: f64,
}

impl Discount {
    fn new(rate: f64, periods: f64) -> Self {
        let exponent = -periods * rate.ln_1p();
        Self {
            factor: exponent.exp(),
            annuity: -exponent.exp_m1() / rate,
        }
    }
}

fn pv_value(
    rate: f64,
    periods: f64,
    payment: f64,
    future_value: f64,
    timing: bool,
) -> Result<f64, FormulaError> {
    let PeriodicTerms { growth, annuity } = periodic_terms(rate, periods)?;
    if growth == 0.0 {
        return Err(FormulaError::DivZero);
    }
    finite(-(future_value + payment * timing_factor(rate, timing) * annuity) / growth)
}

fn fv_value(
    rate: f64,
    periods: f64,
    payment: f64,
    present_value: f64,
    timing: bool,
) -> Result<f64, FormulaError> {
    let PeriodicTerms { growth, annuity } = periodic_terms(rate, periods)?;
    finite(-(present_value * growth + payment * timing_factor(rate, timing) * annuity))
}

fn pmt_value(loan: Loan) -> Result<f64, FormulaError> {
    let Loan {
        rate,
        periods,
        present_value,
        future_value,
        timing,
    } = loan;
    if periods == 0.0 || rate <= -1.0 {
        return Err(FormulaError::Num);
    }
    if rate == 0.0 {
        return finite(-(present_value + future_value) / periods);
    }

    let Discount { factor, annuity } = Discount::new(rate, periods);
    finite(-(present_value + future_value * factor) / (timing_factor(rate, timing) * annuity))
}

fn cashflow_number(entry: &FuncValue) -> Result<Option<f64>, FormulaError> {
    if !entry.from_range && matches!(entry.value, Value::Blank) {
        Ok(Some(0.0))
    } else {
        aggregate_number(&entry.value, entry.from_range)
    }
}

const fn finite(value: f64) -> Result<f64, FormulaError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(FormulaError::Num)
    }
}
