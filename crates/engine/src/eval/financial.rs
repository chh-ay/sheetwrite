use crate::calc::Func;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value, MAX_FUNCTION_ARGS};

use super::functions::{number_arg, require_arity, FuncAccumulator, FuncValue};
use super::math::excel_power_of;
use super::value::aggregate_number;

const ROOT_BRACKET_STEPS: usize = 14;
const ROOT_SOLVE_STEPS: usize = 100;
/// A root is accepted once the cashflows cancel to a few roundings of their
/// size, so the rate is right to its last digits, as Excel's usually is.
const ROOT_VALUE_REL_TOLERANCE: f64 = 8.0 * f64::EPSILON;
/// When the bracket is this narrow and the cashflows still do not cancel that
/// closely, rounding noise has the last word: the midpoint is accepted if they
/// cancel within this.
const ROOT_VALUE_ACCEPTED_TOLERANCE: f64 = 1e-12;
const ROOT_X_ABS_TOLERANCE: f64 = 1e-18;
const ROOT_X_REL_TOLERANCE: f64 = 4.0 * f64::EPSILON;
const ROOT_X_MIN: f64 = -36.0;
const ROOT_X_MAX: f64 = 700.0;

/// The search of RATE and IRR, verified in Excel 16.0.20625: below which step
/// of the rate and which remaining value it stops.
const SECANT_LAST_STEP: f64 = 1e-7;
const SECANT_LAST_VALUE: f64 = 1e-7;
/// The value of millions may never come below [`SECANT_LAST_VALUE`], as its
/// last digits are worth more. Excel finds the rate of such loans, so this
/// share of the amounts is enough then.
const SECANT_ROUNDING: f64 = 1e-9;
/// How far RATE's second rate lies below the guess.
const RATE_SECOND_GUESS: f64 = -0.001;
/// Excel finds rates after 200 steps and gives up on one that takes 210. Where
/// between them the limit lies isn't recorded.
const RATE_STEPS: usize = 200;
/// IRR searches the discount factor, 1 / (1 + rate), and its second place lies
/// this far above the first.
const IRR_SECOND_FACTOR: f64 = 0.001;
/// Excel finds the rate of every recorded series within 100 steps.
const IRR_STEPS: usize = 100;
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
    // The solver samples the cashflows dozens of times (40 for six yearly
    // cashflows from a 0.1 guess), so each entry is read as a number once
    // and every sample is only multiply-adds.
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
    // Where it finds none from the guess, Excel starts again from 0. For a
    // heavy loss, neither may lead to the rate. What Excel shows then isn't
    // recorded, so the closest rate to the guess is the result.
    find_internal_rate(&cashflows, guess)
        .or_else(|| find_internal_rate(&cashflows, 0.0))
        .map_or_else(
            || solve_root(guess, |log_growth| irr_sample(&cashflows, log_growth)),
            Ok,
        )
}

fn find_internal_rate(cashflows: &[f64], guess: f64) -> Option<f64> {
    let first = 1.0 / (1.0 + guess);
    let search = Secant {
        first,
        second: first + IRR_SECOND_FACTOR,
        steps: IRR_STEPS,
        scale: cashflows.iter().map(|cashflow| cashflow.abs()).sum(),
        is_last_step: |before, factor| {
            let growth = 1.0 / factor;
            before > 0.0
                && factor > 0.0
                && (growth - 1.0 / before).abs() < SECANT_LAST_STEP * growth.max(1.0)
        },
    };
    let factor = search.root(|factor| {
        cashflows
            .iter()
            .rev()
            .fold(0.0, |value, cashflow| value * factor + cashflow)
    })?;
    Some(1.0 / factor - 1.0)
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
        steps: RATE_STEPS,
        scale: terms.size(),
        is_last_step: |before, rate| (rate - before).abs() < SECANT_LAST_STEP,
    };
    search
        .root(|rate| terms.future_balance(rate))
        .filter(|rate| 1.0 + rate > RATE_ABOVE_MINUS_ONE)
        .ok_or(FormulaError::Num)
}

/// Excel's own search, the secant method, so that a result has its last digits
/// and there is none where Excel finds none.
struct Secant {
    first: f64,
    second: f64,
    steps: usize,
    /// The size of the amounts, which [`SECANT_ROUNDING`] is a share of.
    scale: f64,
    /// Whether the step between two places is short enough to end with.
    is_last_step: fn(f64, f64) -> bool,
}

impl Secant {
    /// The place where `value_at` is 0.
    fn root(&self, value_at: impl Fn(f64) -> f64) -> Option<f64> {
        let mut before = self.first;
        let mut place = self.second;
        let mut value_before = value_at(before);
        let mut value = value_at(place);
        let mut found = None;
        for _ in 0..self.steps {
            let next = place - value * (place - before) / (value - value_before);
            // After two equal values, or beyond the largest number.
            if !next.is_finite() {
                break;
            }
            before = place;
            value_before = value;
            place = next;
            value = value_at(place);
            if (self.is_last_step)(before, place) {
                if value.abs() < SECANT_LAST_VALUE {
                    return Some(place);
                }
                if value.abs() <= SECANT_ROUNDING * self.scale {
                    found = Some(place);
                }
            }
        }
        found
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

#[derive(Clone, Copy)]
struct RootSample {
    value: f64,
    scale: f64,
}

impl RootSample {
    const fn new(value: f64, scale: f64) -> Result<Self, FormulaError> {
        if value.is_nan() || scale.is_nan() {
            Err(FormulaError::Num)
        } else {
            Ok(Self { value, scale })
        }
    }

    fn converged(self) -> bool {
        self.within(ROOT_VALUE_REL_TOLERANCE)
    }

    fn within(self, tolerance: f64) -> bool {
        self.value.is_finite()
            && self.scale.is_finite()
            && self.scale > 0.0
            && (self.value == 0.0 || self.value.abs() <= tolerance * self.scale)
    }
}

fn irr_sample(cashflows: &[f64], log_growth: f64) -> Result<RootSample, FormulaError> {
    let inverse_growth = (-log_growth).exp();
    let mut value = 0.0;
    let mut scale = 0.0;
    for &cashflow in cashflows.iter().rev() {
        value = value * inverse_growth + cashflow;
        scale = scale * inverse_growth + cashflow.abs();
    }
    RootSample::new(value, scale)
}

#[derive(Clone, Copy)]
struct RootBracket {
    low_x: f64,
    low: RootSample,
    high_x: f64,
    high: RootSample,
}

fn solve_root(
    guess: f64,
    mut sample: impl FnMut(f64) -> Result<RootSample, FormulaError>,
) -> Result<f64, FormulaError> {
    if guess <= -1.0 {
        return Err(FormulaError::Value);
    }
    let initial_x = guess.ln_1p();
    if !initial_x.is_finite() || !(ROOT_X_MIN..=ROOT_X_MAX).contains(&initial_x) {
        return Err(FormulaError::Num);
    }

    let initial = sample(initial_x)?;
    if initial.converged() {
        return rate_from_x(initial_x);
    }

    let mut left_x = initial_x;
    let mut left = initial;
    let mut right_x = initial_x;
    let mut right = initial;
    let mut step = 0.125;
    for _ in 0..ROOT_BRACKET_STEPS {
        let mut left_bracket = None;
        let next_left_x = (left_x - step).max(ROOT_X_MIN);
        if next_left_x < left_x {
            let next_left = sample(next_left_x)?;
            if next_left.converged() {
                return rate_from_x(next_left_x);
            }
            if opposite_signs(next_left, left) {
                left_bracket = Some(RootBracket {
                    low_x: next_left_x,
                    low: next_left,
                    high_x: left_x,
                    high: left,
                });
            }
            left_x = next_left_x;
            left = next_left;
        }

        let mut right_bracket = None;
        let next_right_x = (right_x + step).min(ROOT_X_MAX);
        if next_right_x > right_x {
            let next_right = sample(next_right_x)?;
            if next_right.converged() {
                return rate_from_x(next_right_x);
            }
            if opposite_signs(right, next_right) {
                right_bracket = Some(RootBracket {
                    low_x: right_x,
                    low: right,
                    high_x: next_right_x,
                    high: next_right,
                });
            }
            right_x = next_right_x;
            right = next_right;
        }

        if let Some(bracket) = choose_bracket(left_bracket, right_bracket, initial_x) {
            return solve_bracket(bracket, &mut sample);
        }
        if left_x == ROOT_X_MIN && right_x == ROOT_X_MAX {
            break;
        }
        step *= 2.0;
    }
    Err(FormulaError::Num)
}

fn choose_bracket(
    left_bracket: Option<RootBracket>,
    right_bracket: Option<RootBracket>,
    initial_x: f64,
) -> Option<RootBracket> {
    match (left_bracket, right_bracket) {
        (Some(left), Some(right)) => {
            if bracket_distance(left, initial_x) <= bracket_distance(right, initial_x) {
                Some(left)
            } else {
                Some(right)
            }
        }
        (Some(bracket), None) | (None, Some(bracket)) => Some(bracket),
        (None, None) => None,
    }
}

fn bracket_distance(bracket: RootBracket, initial_x: f64) -> f64 {
    let estimate = secant_candidate(bracket).unwrap_or((bracket.low_x + bracket.high_x) * 0.5);
    (estimate - initial_x).abs()
}

fn solve_bracket(
    mut bracket: RootBracket,
    sample: &mut impl FnMut(f64) -> Result<RootSample, FormulaError>,
) -> Result<f64, FormulaError> {
    for _ in 0..ROOT_SOLVE_STEPS {
        let width = bracket.high_x - bracket.low_x;
        let tolerance = ROOT_X_ABS_TOLERANCE
            + ROOT_X_REL_TOLERANCE * bracket.low_x.abs().max(bracket.high_x.abs());
        if width <= tolerance {
            let midpoint = (bracket.low_x + bracket.high_x) * 0.5;
            if sample(midpoint)?.within(ROOT_VALUE_ACCEPTED_TOLERANCE) {
                return rate_from_x(midpoint);
            }
            return Err(FormulaError::Num);
        }

        let lower_third = bracket.low_x + width / 3.0;
        let upper_third = bracket.high_x - width / 3.0;
        let candidate = secant_candidate(bracket)
            .filter(|candidate| *candidate >= lower_third && *candidate <= upper_third)
            .unwrap_or((bracket.low_x + bracket.high_x) * 0.5);
        let candidate_sample = sample(candidate)?;
        if candidate_sample.converged() {
            return rate_from_x(candidate);
        }
        if opposite_signs(bracket.low, candidate_sample) {
            bracket.high_x = candidate;
            bracket.high = candidate_sample;
        } else {
            bracket.low_x = candidate;
            bracket.low = candidate_sample;
        }
    }
    Err(FormulaError::Num)
}

fn secant_candidate(bracket: RootBracket) -> Option<f64> {
    if !bracket.low.value.is_finite() || !bracket.high.value.is_finite() {
        return None;
    }
    let scale = bracket.low.value.abs().max(bracket.high.value.abs());
    if scale == 0.0 {
        return None;
    }
    let low = bracket.low.value / scale;
    let high = bracket.high.value / scale;
    let denominator = high - low;
    if denominator == 0.0 {
        return None;
    }
    let candidate = bracket.low_x - low * (bracket.high_x - bracket.low_x) / denominator;
    candidate.is_finite().then_some(candidate)
}

const fn opposite_signs(left: RootSample, right: RootSample) -> bool {
    left.value.is_sign_positive() != right.value.is_sign_positive()
}

fn rate_from_x(log_growth: f64) -> Result<f64, FormulaError> {
    let rate = log_growth.exp_m1();
    if rate.is_finite() && rate > -1.0 {
        Ok(rate)
    } else {
        Err(FormulaError::Num)
    }
}
