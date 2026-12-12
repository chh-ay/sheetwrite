//! Scalar probability distributions for the opt-in analysis engine.

use super::super::functions::{require_arity, FuncAccumulator};
use super::arguments::{bool_arg, number_arg};
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(
        non_camel_case_types,
        clippy::upper_case_acronyms,
        reason = "variants spell the Excel names, with `_` for `.`"
    )]
    BETA_DIST = "BETA.DIST",
    BETA_INV = "BETA.INV",
    BINOM_DIST = "BINOM.DIST",
    CHISQ_DIST = "CHISQ.DIST",
    CHISQ_DIST_RT = "CHISQ.DIST.RT",
    CHISQ_INV = "CHISQ.INV",
    CHISQ_INV_RT = "CHISQ.INV.RT",
    CONFIDENCE_NORM = "CONFIDENCE.NORM",
    CONFIDENCE_T = "CONFIDENCE.T",
    EXPON_DIST = "EXPON.DIST",
    F_DIST = "F.DIST",
    F_DIST_RT = "F.DIST.RT",
    F_INV = "F.INV",
    F_INV_RT = "F.INV.RT",
    FISHER,
    FISHERINV,
    GAMMA,
    GAMMA_DIST = "GAMMA.DIST",
    GAMMA_INV = "GAMMA.INV",
    GAMMALN,
    GAMMALN_PRECISE = "GAMMALN.PRECISE",
    GAUSS,
    LOGNORM_DIST = "LOGNORM.DIST",
    LOGNORM_INV = "LOGNORM.INV",
    NORM_DIST = "NORM.DIST",
    NORM_INV = "NORM.INV",
    NORM_S_DIST = "NORM.S.DIST",
    NORM_S_INV = "NORM.S.INV",
    PHI,
    POISSON_DIST = "POISSON.DIST",
    STANDARDIZE,
    T_DIST = "T.DIST",
    T_DIST_2T = "T.DIST.2T",
    T_DIST_RT = "T.DIST.RT",
    T_INV = "T.INV",
    T_INV_2T = "T.INV.2T",
    WEIBULL_DIST = "WEIBULL.DIST",
}

const MAX_ITERATIONS: usize = 10_000;
const MAX_INVERSE_ITERATIONS: usize = 1_100;
const RELATIVE_TOLERANCE: f64 = 4.0 * f64::EPSILON;
const CONTINUED_FRACTION_FLOOR: f64 = 1e-300;
const MAX_DEGREES: f64 = 1e10;
const LOG_SQRT_TWO_PI: f64 = 0.9189385332046727;
const HALF: f64 = 0.5;
/// The relative rounding error of a continued-fraction cumulative
/// probability.
const CUMULATIVE_TOLERANCE: f64 = 64.0 * f64::EPSILON;

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    calculate(function, values).map_or_else(Value::Error, |number| {
        if number.is_finite() {
            Value::number(number)
        } else {
            Value::Error(FormulaError::Num)
        }
    })
}

/// `right` for the right tail, else `left`.
const fn tail(is_right: bool, right: f64, left: f64) -> f64 {
    if is_right {
        right
    } else {
        left
    }
}

/// The fewest and most arguments `function` takes.
const fn arity(function: Function) -> (usize, usize) {
    match function {
        Function::BETA_DIST => (4, 6),
        Function::BETA_INV => (3, 5),
        Function::NORM_DIST
        | Function::BINOM_DIST
        | Function::GAMMA_DIST
        | Function::WEIBULL_DIST
        | Function::F_DIST
        | Function::LOGNORM_DIST => (4, 4),
        Function::NORM_INV
        | Function::T_DIST
        | Function::CHISQ_DIST
        | Function::F_DIST_RT
        | Function::F_INV
        | Function::F_INV_RT
        | Function::POISSON_DIST
        | Function::EXPON_DIST
        | Function::GAMMA_INV
        | Function::LOGNORM_INV
        | Function::CONFIDENCE_NORM
        | Function::CONFIDENCE_T
        | Function::STANDARDIZE => (3, 3),
        Function::NORM_S_DIST
        | Function::T_DIST_2T
        | Function::T_DIST_RT
        | Function::T_INV
        | Function::T_INV_2T
        | Function::CHISQ_DIST_RT
        | Function::CHISQ_INV
        | Function::CHISQ_INV_RT => (2, 2),
        Function::NORM_S_INV
        | Function::GAMMA
        | Function::GAMMALN
        | Function::GAMMALN_PRECISE
        | Function::FISHER
        | Function::FISHERINV
        | Function::PHI
        | Function::GAUSS => (1, 1),
    }
}

/// `function` of the first argument `input` and the rest of `values`, by the
/// distribution family it belongs to.
fn calculate(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    let (minimum, maximum) = arity(function);
    require_arity(values, minimum, maximum)?;
    let input = number_arg(values, 0, None)?;
    match function {
        Function::NORM_S_DIST if bool_arg(values, 1, None)? => normal_cdf(input),
        Function::PHI | Function::NORM_S_DIST => Ok(normal_density(input)),
        Function::GAUSS => {
            Ok(input.signum() * HALF * gamma_probability(HALF, input * input * HALF, false)?)
        }
        Function::FISHER => {
            ensure(input.abs() < 1.0)?;
            Ok(HALF * (input.ln_1p() - (-input).ln_1p()))
        }
        Function::FISHERINV => Ok(input.tanh()),
        Function::GAMMA => gamma(input),
        Function::GAMMALN | Function::GAMMALN_PRECISE => {
            ensure(input > 0.0)?;
            Ok(log_gamma(input))
        }
        Function::NORM_S_INV => normal_inverse(input),
        Function::NORM_DIST
        | Function::NORM_INV
        | Function::LOGNORM_DIST
        | Function::LOGNORM_INV
        | Function::STANDARDIZE => normal(function, input, values),
        Function::T_DIST
        | Function::T_DIST_2T
        | Function::T_DIST_RT
        | Function::T_INV
        | Function::T_INV_2T => student(function, input, values),
        Function::CHISQ_DIST
        | Function::CHISQ_DIST_RT
        | Function::CHISQ_INV
        | Function::CHISQ_INV_RT => chi_square(function, input, values),
        Function::F_DIST | Function::F_DIST_RT | Function::F_INV | Function::F_INV_RT => {
            fisher_snedecor(function, input, values)
        }
        Function::GAMMA_DIST | Function::GAMMA_INV => gamma_family(function, input, values),
        Function::BETA_DIST | Function::BETA_INV => beta_family(function, input, values),
        Function::BINOM_DIST => binomial(input, values),
        Function::POISSON_DIST => poisson(input, values),
        Function::EXPON_DIST => exponential(input, values),
        Function::WEIBULL_DIST => weibull(input, values),
        Function::CONFIDENCE_NORM | Function::CONFIDENCE_T => confidence(function, input, values),
    }
}

/// NORM.DIST, NORM.INV, LOGNORM.DIST, LOGNORM.INV and STANDARDIZE, of a mean
/// and a standard deviation.
fn normal(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let mean = number_arg(values, 1, None)?;
    let deviation = number_arg(values, 2, None)?;
    ensure(deviation > 0.0)?;
    if function == Function::STANDARDIZE {
        Ok((input - mean) / deviation)
    } else if function == Function::NORM_INV {
        Ok(mean + deviation * normal_inverse(input)?)
    } else if function == Function::LOGNORM_INV {
        Ok((mean + deviation * normal_inverse(input)?).exp())
    } else {
        let is_log = function == Function::LOGNORM_DIST;
        ensure(!is_log || input > 0.0)?;
        let standardized = ((if is_log { input.ln() } else { input }) - mean) / deviation;
        if bool_arg(values, 3, None)? {
            normal_cdf(standardized)
        } else {
            Ok(normal_density(standardized) / deviation / if is_log { input } else { 1.0 })
        }
    }
}

/// Student's t distribution: T.DIST, T.DIST.2T, T.DIST.RT, T.INV and T.INV.2T.
fn student(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let degrees = degrees_arg(values, 1)?;
    if function == Function::T_INV {
        student_inverse(input, degrees)
    } else if function == Function::T_INV_2T {
        ensure(input > 0.0 && input <= 1.0)?;
        positive_inverse(input * HALF, |point| student_tail(point, degrees), true)
    } else if function == Function::T_DIST_2T {
        ensure(input >= 0.0)?;
        Ok(2.0 * student_tail(input, degrees)?)
    } else if function == Function::T_DIST_RT {
        let tail = student_tail(input.abs(), degrees)?;
        Ok(if input < 0.0 { 1.0 - tail } else { tail })
    } else if bool_arg(values, 2, None)? {
        let tail = student_tail(input.abs(), degrees)?;
        Ok(if input < 0.0 { tail } else { 1.0 - tail })
    } else {
        Ok((log_gamma((degrees + 1.0) * HALF)
            - log_gamma(degrees * HALF)
            - HALF * (degrees.ln() + std::f64::consts::PI.ln())
            - (degrees + 1.0) * HALF * (input * input / degrees).ln_1p())
        .exp())
    }
}

/// The chi-squared distribution: CHISQ.DIST, CHISQ.DIST.RT, CHISQ.INV and
/// CHISQ.INV.RT.
fn chi_square(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let shape = degrees_arg(values, 1)? * HALF;
    let is_right = matches!(function, Function::CHISQ_DIST_RT | Function::CHISQ_INV_RT);
    if matches!(function, Function::CHISQ_INV | Function::CHISQ_INV_RT) {
        gamma_inverse(input, shape, 2.0, is_right)
    } else {
        ensure(input >= 0.0)?;
        if is_right || bool_arg(values, 2, None)? {
            gamma_probability(shape, input * HALF, is_right)
        } else {
            gamma_density(input, shape, 2.0)
        }
    }
}

/// The F distribution: F.DIST, F.DIST.RT, F.INV and F.INV.RT.
fn fisher_snedecor(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let numerator = degrees_arg(values, 1)?;
    let denominator = degrees_arg(values, 2)?;
    let is_right = matches!(function, Function::F_DIST_RT | Function::F_INV_RT);
    if matches!(function, Function::F_INV | Function::F_INV_RT) {
        return f_inverse(input, numerator, denominator, is_right);
    }
    ensure(input >= 0.0)?;
    if is_right || bool_arg(values, 3, None)? {
        f_probability(input, numerator, denominator, is_right)
    } else if input == 0.0 {
        if numerator < 2.0 {
            Err(FormulaError::Num)
        } else {
            Ok(if numerator == 2.0 { 1.0 } else { 0.0 })
        }
    } else {
        let ratio = numerator / denominator;
        Ok(
            ((numerator * HALF - 1.0) * input.ln() + numerator * HALF * ratio.ln()
                - log_beta(numerator * HALF, denominator * HALF)
                - (numerator + denominator) * HALF * (ratio * input).ln_1p())
            .exp(),
        )
    }
}

/// GAMMA.DIST and GAMMA.INV, of a shape and a scale.
fn gamma_family(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let shape = number_arg(values, 1, None)?;
    let scale = number_arg(values, 2, None)?;
    ensure(shape > 0.0 && scale > 0.0)?;
    if function == Function::GAMMA_INV {
        gamma_inverse(input, shape, scale, false)
    } else {
        ensure(input >= 0.0)?;
        if bool_arg(values, 3, None)? {
            gamma_probability(shape, input / scale, false)
        } else {
            gamma_density(input, shape, scale)
        }
    }
}

/// BETA.DIST and BETA.INV, of alpha, beta and optional bounds.
fn beta_family(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let alpha = number_arg(values, 1, None)?;
    let beta = number_arg(values, 2, None)?;
    let is_inverse = function == Function::BETA_INV;
    let bound_index = if is_inverse { 3 } else { 4 };
    let lower = number_arg(values, bound_index, Some(0.0))?;
    let upper = number_arg(values, bound_index + 1, Some(1.0))?;
    ensure(alpha > 0.0 && beta > 0.0 && upper > lower)?;
    if is_inverse {
        // A probability of 1 is #NUM!, though the page allows it
        // (verified in Excel 16.0.20625).
        ensure(input > 0.0 && input < 1.0)?;
        Ok(lower + (upper - lower) * beta_inverse(input, alpha, beta)?)
    } else {
        ensure(input >= lower && input <= upper)?;
        let point = (input - lower) / (upper - lower);
        if bool_arg(values, 3, None)? {
            beta_probability(point, alpha, beta)
        } else {
            Ok(beta_density(point, alpha, beta)? / (upper - lower))
        }
    }
}

/// BINOM.DIST of `input` successes.
fn binomial(input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let successes = input.trunc();
    let trials = number_arg(values, 1, None)?.trunc();
    let probability = number_arg(values, 2, None)?;
    ensure(successes >= 0.0 && trials >= successes && (0.0..=1.0).contains(&probability))?;
    let is_cumulative = bool_arg(values, 3, None)?;
    if probability == 0.0 {
        return Ok(if is_cumulative || successes == 0.0 {
            1.0
        } else {
            0.0
        });
    }
    if probability == 1.0 {
        return Ok(if successes == trials { 1.0 } else { 0.0 });
    }
    if is_cumulative {
        if successes == trials {
            Ok(1.0)
        } else {
            beta_probability(1.0 - probability, trials - successes, successes + 1.0)
        }
    } else {
        Ok((log_gamma(trials + 1.0)
            - log_gamma(successes + 1.0)
            - log_gamma(trials - successes + 1.0)
            + successes * probability.ln()
            + (trials - successes) * (-probability).ln_1p())
        .exp())
    }
}

/// POISSON.DIST of `input` occurrences.
fn poisson(input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let occurrences = input.trunc();
    let mean = number_arg(values, 1, None)?;
    ensure(input >= 0.0 && mean >= 0.0)?;
    if bool_arg(values, 2, None)? {
        gamma_probability(occurrences + 1.0, mean, true)
    } else if mean == 0.0 {
        Ok(if occurrences == 0.0 { 1.0 } else { 0.0 })
    } else {
        Ok((occurrences * mean.ln() - mean - log_gamma(occurrences + 1.0)).exp())
    }
}

/// EXPON.DIST at `input`.
fn exponential(input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let rate = number_arg(values, 1, None)?;
    ensure(input >= 0.0 && rate > 0.0)?;
    if bool_arg(values, 2, None)? {
        Ok(-(-rate * input).exp_m1())
    } else {
        Ok(rate * (-rate * input).exp())
    }
}

/// WEIBULL.DIST at `input`.
fn weibull(input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let shape = number_arg(values, 1, None)?;
    let scale = number_arg(values, 2, None)?;
    ensure(input >= 0.0 && shape > 0.0 && scale > 0.0)?;
    let power = (input / scale).powf(shape);
    if bool_arg(values, 3, None)? {
        Ok(-(-power).exp_m1())
    } else if input == 0.0 {
        ensure(shape >= 1.0)?;
        Ok(if shape == 1.0 { 1.0 / scale } else { 0.0 })
    } else {
        Ok((shape.ln() - scale.ln() + (shape - 1.0) * (input / scale).ln() - power).exp())
    }
}

/// CONFIDENCE.NORM and CONFIDENCE.T at significance `input`. Excel takes
/// CONFIDENCE.NORM's critical value as the quantile of `1 - input/2`.
fn confidence(function: Function, input: f64, values: &FuncAccumulator) -> FormulaResult<f64> {
    let deviation = number_arg(values, 1, None)?;
    let size = number_arg(values, 2, None)?.trunc();
    ensure(input > 0.0 && input < 1.0 && deviation > 0.0 && size >= 1.0)?;
    let critical = if function == Function::CONFIDENCE_NORM {
        normal_inverse(1.0 - input * HALF)?
    } else {
        if size == 1.0 {
            return Err(FormulaError::DivZero);
        }
        positive_inverse(input * HALF, |point| student_tail(point, size - 1.0), true)?
    };
    Ok(critical * deviation / size.sqrt())
}

pub(super) const fn ensure(is_valid: bool) -> Result<(), FormulaError> {
    if is_valid {
        Ok(())
    } else {
        Err(FormulaError::Num)
    }
}

pub(super) fn degrees_arg(values: &FuncAccumulator, index: usize) -> FormulaResult<f64> {
    let degrees = number_arg(values, index, None)?.trunc();
    ensure((1.0..=MAX_DEGREES).contains(&degrees))?;
    Ok(degrees)
}

// Lanczos coefficients (g = 7), evaluated in log space to avoid overflow.
pub(super) fn log_gamma(input: f64) -> f64 {
    const COEFFICIENTS: [f64; 9] = [
        0.9999999999998099,
        676.5203681218851,
        -1259.1392167224028,
        771.3234287776531,
        -176.6150291621406,
        12.507343278686905,
        -0.13857109526572012,
        9.984369578019572e-6,
        1.5056327351493116e-7,
    ];
    const LANCZOS_SHIFT: f64 = 7.5;
    if input < HALF {
        return std::f64::consts::PI.ln()
            - (std::f64::consts::PI * input).sin().abs().ln()
            - log_gamma(1.0 - input);
    }
    let shifted = input - 1.0;
    let mut sum = COEFFICIENTS[0];
    for (index, coefficient) in COEFFICIENTS.iter().enumerate().skip(1) {
        sum += coefficient / (shifted + index as f64);
    }
    let base = shifted + LANCZOS_SHIFT;
    LOG_SQRT_TWO_PI + (shifted + HALF) * base.ln() - base + sum.ln()
}

fn gamma(input: f64) -> FormulaResult<f64> {
    ensure(input != 0.0 && !(input < 0.0 && input == input.trunc()))?;
    let magnitude = log_gamma(input).exp();
    Ok(if input < 0.0 {
        magnitude.copysign((std::f64::consts::PI * input).sin())
    } else {
        magnitude
    })
}

fn log_beta(alpha: f64, beta: f64) -> f64 {
    log_gamma(alpha) + log_gamma(beta) - log_gamma(alpha + beta)
}

fn gamma_density(input: f64, shape: f64, scale: f64) -> FormulaResult<f64> {
    if input == 0.0 {
        ensure(shape >= 1.0)?;
        return Ok(if shape == 1.0 { 1.0 / scale } else { 0.0 });
    }
    Ok(
        ((shape - 1.0) * (input / scale).ln() - input / scale - log_gamma(shape) - scale.ln())
            .exp(),
    )
}

fn fraction_floor(value: f64) -> f64 {
    if value.abs() < CONTINUED_FRACTION_FLOOR {
        CONTINUED_FRACTION_FLOOR.copysign(value)
    } else {
        value
    }
}

// Uses the series for P when input < shape + 1, and the modified Lentz continued fraction for Q
// otherwise; the other tail is 1 minus the computed one. A very small tail lies in the
// region that computes it directly, so it keeps its precision.
pub(super) fn gamma_probability(shape: f64, input: f64, is_right: bool) -> FormulaResult<f64> {
    if input == 0.0 {
        return Ok(if is_right { 1.0 } else { 0.0 });
    }
    if input.is_infinite() {
        return Ok(if is_right { 0.0 } else { 1.0 });
    }
    gamma_probability_with_log(shape, input, is_right, log_gamma(shape))
}

fn gamma_probability_with_log(
    shape: f64,
    input: f64,
    is_right: bool,
    log_shape: f64,
) -> FormulaResult<f64> {
    if input == 0.0 {
        return Ok(if is_right { 1.0 } else { 0.0 });
    }
    if input.is_infinite() {
        return Ok(if is_right { 0.0 } else { 1.0 });
    }
    let factor = (shape * input.ln() - input - log_shape).exp();
    if input < shape + 1.0 {
        let mut term = 1.0 / shape;
        let mut sum = term;
        for index in 1..=MAX_ITERATIONS {
            term *= input / (shape + index as f64);
            sum += term;
            if term.abs() <= sum.abs() * RELATIVE_TOLERANCE {
                let lower = (factor * sum).clamp(0.0, 1.0);
                return Ok(tail(is_right, 1.0 - lower, lower));
            }
        }
    } else {
        let mut denominator = input + 1.0 - shape;
        let mut forward = 1.0 / CONTINUED_FRACTION_FLOOR;
        let mut reciprocal = 1.0 / fraction_floor(denominator);
        let mut fraction = reciprocal;
        for index in 1..=MAX_ITERATIONS {
            let coefficient = -(index as f64) * (index as f64 - shape);
            denominator += 2.0;
            reciprocal = 1.0 / fraction_floor(coefficient * reciprocal + denominator);
            forward = fraction_floor(denominator + coefficient / forward);
            let change = reciprocal * forward;
            fraction *= change;
            if (change - 1.0).abs() <= RELATIVE_TOLERANCE {
                let upper = (factor * fraction).clamp(0.0, 1.0);
                return Ok(tail(is_right, upper, 1.0 - upper));
            }
        }
    }
    Err(FormulaError::Num)
}

fn beta_fraction(input: f64, alpha: f64, beta: f64) -> FormulaResult<f64> {
    let total = alpha + beta;
    let mut forward = 1.0;
    let mut reciprocal = 1.0 / fraction_floor(1.0 - total * input / (alpha + 1.0));
    let mut fraction = reciprocal;
    for index in 1..=MAX_ITERATIONS {
        let step = index as f64;
        let twice = 2.0 * step;
        let first = step * (beta - step) * input / ((alpha + twice - 1.0) * (alpha + twice));
        let second =
            -(alpha + step) * (total + step) * input / ((alpha + twice) * (alpha + twice + 1.0));
        for coefficient in [first, second] {
            reciprocal = 1.0 / fraction_floor(1.0 + coefficient * reciprocal);
            forward = fraction_floor(1.0 + coefficient / forward);
            let change = reciprocal * forward;
            fraction *= change;
            if coefficient == second && (change - 1.0).abs() <= RELATIVE_TOLERANCE {
                return Ok(fraction);
            }
        }
    }
    Err(FormulaError::Num)
}

pub(super) fn beta_probability(input: f64, alpha: f64, beta: f64) -> FormulaResult<f64> {
    if input <= 0.0 {
        return Ok(0.0);
    }
    if input >= 1.0 {
        return Ok(1.0);
    }
    beta_probability_with_log(input, alpha, beta, log_beta(alpha, beta))
}

fn beta_probability_with_log(
    input: f64,
    alpha: f64,
    beta: f64,
    log_normalizer: f64,
) -> FormulaResult<f64> {
    if input <= 0.0 {
        return Ok(0.0);
    }
    if input >= 1.0 {
        return Ok(1.0);
    }
    let factor = (alpha * input.ln() + beta * (-input).ln_1p() - log_normalizer).exp();
    let probability = if input < (alpha + 1.0) / (alpha + beta + 2.0) {
        factor * beta_fraction(input, alpha, beta)? / alpha
    } else {
        1.0 - factor * beta_fraction(1.0 - input, beta, alpha)? / beta
    };
    Ok(probability.clamp(0.0, 1.0))
}

fn beta_density(input: f64, alpha: f64, beta: f64) -> FormulaResult<f64> {
    if input == 0.0 {
        ensure(alpha >= 1.0)?;
        return Ok(if alpha == 1.0 { beta } else { 0.0 });
    }
    if input == 1.0 {
        ensure(beta >= 1.0)?;
        return Ok(if beta == 1.0 { alpha } else { 0.0 });
    }
    Ok(
        ((alpha - 1.0) * input.ln() + (beta - 1.0) * (-input).ln_1p() - log_beta(alpha, beta))
            .exp(),
    )
}

fn normal_density(input: f64) -> f64 {
    (-input * input * HALF - LOG_SQRT_TWO_PI).exp()
}

pub(super) fn normal_cdf(input: f64) -> FormulaResult<f64> {
    let tail = HALF * gamma_probability(HALF, input * input * HALF, true)?;
    Ok(if input < 0.0 { tail } else { 1.0 - tail })
}

/// The rational approximations of Wichura's algorithm AS 241 (Applied
/// Statistics 37, 1988) for the standard normal quantile, highest power
/// first.
const CENTRAL_NUMERATOR: [f64; 8] = [
    2509.0809287301227,
    33430.57558358813,
    67265.7709270087,
    45921.95393154987,
    13731.69376550946,
    1971.5909503065513,
    133.14166789178438,
    3.3871328727963665,
];
const CENTRAL_DENOMINATOR: [f64; 8] = [
    5226.495278852854,
    28729.085735721943,
    39307.89580009271,
    21213.794301586597,
    5394.196021424751,
    687.1870074920579,
    42.31333070160091,
    1.0,
];
const NEAR_NUMERATOR: [f64; 8] = [
    0.0007745450142783414,
    0.022723844989269184,
    0.2417807251774506,
    1.2704582524523684,
    3.6478483247632045,
    5.769497221460691,
    4.630337846156546,
    1.4234371107496835,
];
const NEAR_DENOMINATOR: [f64; 8] = [
    1.0507500716444169e-9,
    0.0005475938084995345,
    0.015198666563616457,
    0.14810397642748008,
    0.6897673349851,
    1.6763848301838038,
    2.053191626637759,
    1.0,
];
const FAR_NUMERATOR: [f64; 8] = [
    2.0103343992922881e-7,
    2.7115555687434876e-5,
    0.0012426609473880784,
    0.026532189526576124,
    0.29656057182850487,
    1.7848265399172913,
    5.463784911164114,
    6.657904643501103,
];
const FAR_DENOMINATOR: [f64; 8] = [
    2.0442631033899397e-15,
    1.421511758316446e-7,
    1.8463183175100548e-5,
    0.0007868691311456133,
    0.014875361290850615,
    0.1369298809227358,
    0.599832206555888,
    1.0,
];

/// AS 241's split points: the central region `|p - ½| ≤ 0.425`, its
/// shifted square, and the tail variable's shifts.
const CENTRAL_HALF_WIDTH: f64 = 0.425;
const CENTRAL_SHIFT: f64 = 0.180625;
const NEAR_TAIL_SHIFT: f64 = 1.6;
const FAR_TAIL_START: f64 = 5.0;

fn polynomial(coefficients: &[f64], input: f64) -> f64 {
    coefficients
        .iter()
        .fold(0.0, |sum, coefficient| sum * input + coefficient)
}

/// The standard normal quantile of `probability` in (0, 1), by AS 241. Excel's
/// NORM.S.INV uses its own method: AS 241 gives Excel's value bit for bit in
/// about 30% of cases and is otherwise within a few units in the last place.
pub(super) fn normal_inverse(probability: f64) -> FormulaResult<f64> {
    ensure(probability > 0.0 && probability < 1.0)?;
    let offset = probability - HALF;
    if offset.abs() <= CENTRAL_HALF_WIDTH {
        let input = CENTRAL_SHIFT - offset * offset;
        return Ok(polynomial(&CENTRAL_NUMERATOR, input) * offset
            / polynomial(&CENTRAL_DENOMINATOR, input));
    }
    let tail = if offset <= 0.0 {
        probability
    } else {
        1.0 - probability
    };
    let distance = (-tail.ln()).sqrt();
    let quantile = if distance <= FAR_TAIL_START {
        let input = distance - NEAR_TAIL_SHIFT;
        polynomial(&NEAR_NUMERATOR, input) / polynomial(&NEAR_DENOMINATOR, input)
    } else {
        let input = distance - FAR_TAIL_START;
        polynomial(&FAR_NUMERATOR, input) / polynomial(&FAR_DENOMINATOR, input)
    };
    Ok(if offset < 0.0 { -quantile } else { quantile })
}

pub(super) fn student_tail(input: f64, degrees: f64) -> FormulaResult<f64> {
    Ok(HALF * beta_probability(degrees / (degrees + input * input), degrees * HALF, HALF)?)
}

fn student_inverse(probability: f64, degrees: f64) -> FormulaResult<f64> {
    ensure(probability > 0.0 && probability < 1.0)?;
    let is_negative = probability < HALF;
    let tail = if is_negative {
        probability
    } else {
        1.0 - probability
    };
    let alpha = degrees * HALF;
    let log_normalizer = log_beta(alpha, HALF);
    let quantile = positive_inverse(
        tail,
        |point| {
            Ok(HALF
                * beta_probability_with_log(
                    degrees / (degrees + point * point),
                    alpha,
                    HALF,
                    log_normalizer,
                )?)
        },
        true,
    )?;
    Ok(if is_negative { -quantile } else { quantile })
}

pub(super) fn f_probability(
    input: f64,
    numerator: f64,
    denominator: f64,
    is_right: bool,
) -> FormulaResult<f64> {
    if input == 0.0 {
        return Ok(if is_right { 1.0 } else { 0.0 });
    }
    if input.is_infinite() {
        return Ok(if is_right { 0.0 } else { 1.0 });
    }
    let log_normalizer = if is_right {
        log_beta(denominator * HALF, numerator * HALF)
    } else {
        log_beta(numerator * HALF, denominator * HALF)
    };
    f_probability_with_log(input, numerator, denominator, is_right, log_normalizer)
}

fn f_probability_with_log(
    input: f64,
    numerator: f64,
    denominator: f64,
    is_right: bool,
    log_normalizer: f64,
) -> FormulaResult<f64> {
    if is_right {
        beta_probability_with_log(
            1.0 / (1.0 + numerator / denominator * input),
            denominator * HALF,
            numerator * HALF,
            log_normalizer,
        )
    } else {
        let ratio = numerator / denominator * input;
        beta_probability_with_log(
            if ratio.is_infinite() {
                1.0
            } else {
                ratio / (1.0 + ratio)
            },
            numerator * HALF,
            denominator * HALF,
            log_normalizer,
        )
    }
}

fn f_inverse(
    probability: f64,
    numerator: f64,
    denominator: f64,
    is_right: bool,
) -> FormulaResult<f64> {
    ensure((0.0..=1.0).contains(&probability))?;
    let log_normalizer = if is_right {
        log_beta(denominator * HALF, numerator * HALF)
    } else {
        log_beta(numerator * HALF, denominator * HALF)
    };
    positive_inverse(
        probability,
        |point| f_probability_with_log(point, numerator, denominator, is_right, log_normalizer),
        is_right,
    )
}

fn gamma_inverse(probability: f64, shape: f64, scale: f64, is_right: bool) -> FormulaResult<f64> {
    ensure((0.0..=1.0).contains(&probability))?;
    let use_right = if is_right {
        probability <= HALF
    } else {
        probability > HALF
    };
    let target = if use_right == is_right {
        probability
    } else {
        1.0 - probability
    };
    // The shape does not change during bracketing and bisection, so its log-gamma is
    // computed once here.
    let log_shape = log_gamma(shape);
    Ok(scale
        * positive_inverse(
            target,
            |point| gamma_probability_with_log(shape, point, use_right, log_shape),
            use_right,
        )?)
}

fn beta_inverse(probability: f64, alpha: f64, beta: f64) -> FormulaResult<f64> {
    if probability == 0.0 || probability == 1.0 {
        return Ok(probability);
    }
    if probability > HALF {
        return Ok(1.0 - beta_inverse(1.0 - probability, beta, alpha)?);
    }
    let log_normalizer = log_beta(alpha, beta);
    bisect(
        probability,
        0.0,
        1.0,
        |point| beta_probability_with_log(point, alpha, beta, log_normalizer),
        false,
    )
}

fn positive_inverse(
    probability: f64,
    cumulative: impl Fn(f64) -> FormulaResult<f64>,
    is_right: bool,
) -> FormulaResult<f64> {
    let at_zero = cumulative(0.0)?;
    if probability == at_zero {
        return Ok(0.0);
    }
    ensure(if is_right {
        probability > 0.0 && probability < at_zero
    } else {
        probability > at_zero && probability < 1.0
    })?;
    let mut upper = 1.0;
    for _ in 0..MAX_INVERSE_ITERATIONS {
        let at_upper = cumulative(upper)?;
        if if is_right {
            at_upper <= probability
        } else {
            at_upper >= probability
        } {
            return bisect(probability, 0.0, upper, cumulative, is_right);
        }
        upper *= 2.0;
        if !upper.is_finite() {
            break;
        }
    }
    Err(FormulaError::Num)
}

fn bisect(
    probability: f64,
    mut lower: f64,
    mut upper: f64,
    cumulative: impl Fn(f64) -> FormulaResult<f64>,
    is_right: bool,
) -> FormulaResult<f64> {
    for _ in 0..MAX_INVERSE_ITERATIONS {
        let midpoint = lower + (upper - lower) * HALF;
        if midpoint == lower
            || midpoint == upper
            || upper - lower <= RELATIVE_TOLERANCE * midpoint.abs()
        {
            return Ok(midpoint);
        }
        let at_midpoint = cumulative(midpoint)?;
        if if is_right {
            at_midpoint > probability
        } else {
            at_midpoint < probability
        } {
            lower = midpoint;
        } else {
            upper = midpoint;
        }
    }
    Err(FormulaError::Num)
}

/// The natural logarithm of the binomial coefficient `C(total, chosen)`.
fn log_choose(total: f64, chosen: f64) -> f64 {
    log_gamma(total + 1.0) - log_gamma(chosen + 1.0) - log_gamma(total - chosen + 1.0)
}

/// The binomial cumulative probability of at most `successes` successes.
fn binomial_cumulative(successes: f64, trials: f64, probability: f64) -> FormulaResult<f64> {
    if successes >= trials {
        return Ok(1.0);
    }

    beta_probability(1.0 - probability, trials - successes, successes + 1.0)
}

/// The smallest number of successes whose binomial cumulative probability is
/// at least `criterion`. Arguments must already be truncated and validated.
///
/// The cumulative probability rises with the count, so a bisection over the
/// counts needs about log2(`trials`) steps. Past 2^53 not every whole number
/// is a double, so the search runs over the doubles there: each step keeps
/// the midpoint below `upper` and moves `lower` to the next double, and the
/// interval shrinks every time. A cumulative probability within rounding
/// error of `criterion` meets it, so exact cases such as 1/16 for no
/// successes in 4 fair trials stop there.
#[expect(
    clippy::while_float,
    reason = "a bisection: every step moves `upper` down or `lower` to the next double, so it ends"
)]
pub(super) fn binomial_inverse(
    trials: f64,
    probability: f64,
    criterion: f64,
) -> FormulaResult<f64> {
    let threshold = criterion - criterion * CUMULATIVE_TOLERANCE;
    let mut lower = 0.0;
    let mut upper = trials;

    while lower < upper {
        let halfway = (lower + (upper - lower) * HALF).floor();
        let middle = if halfway < upper { halfway } else { lower };

        if binomial_cumulative(middle, trials, probability)? >= threshold {
            upper = middle;
        } else {
            lower = next_count(middle);
        }
    }

    Ok(lower)
}

/// The count after `count`, a whole number at least zero: `count + 1` while
/// that is a double, else the next double up.
fn next_count(count: f64) -> f64 {
    let next = count + 1.0;
    if next > count {
        next
    } else {
        f64::from_bits(count.to_bits() + 1)
    }
}

/// The hypergeometric probability of exactly `sample_successes` successes in
/// a sample of `sample_size` items drawn without replacement. Arguments must
/// already be truncated and validated.
pub(super) fn hypergeometric_mass(
    sample_successes: f64,
    sample_size: f64,
    population_successes: f64,
    population_size: f64,
) -> f64 {
    let failures = population_size - population_successes;
    let sample_failures = sample_size - sample_successes;

    (log_choose(population_successes, sample_successes) + log_choose(failures, sample_failures)
        - log_choose(population_size, sample_size))
    .exp()
}

/// The negative binomial probability of exactly `failures` failures before
/// the `successes`-th success. Arguments must already be truncated and
/// validated.
pub(super) fn negative_binomial_mass(failures: f64, successes: f64, probability: f64) -> f64 {
    if probability == 0.0 {
        return 0.0;
    }

    if probability == 1.0 {
        return if failures == 0.0 { 1.0 } else { 0.0 };
    }

    (log_choose(failures + successes - 1.0, failures)
        + successes * probability.ln()
        + failures * (-probability).ln_1p())
    .exp()
}

#[cfg(test)]
mod tests {
    use super::NAMES;
    use crate::eval::excel_results_tests::DISTRIBUTION_EXAMPLES;

    /// A function added to this family needs its published example too.
    #[test]
    fn every_function_has_a_published_example() {
        for name in NAMES {
            let call = format!("={name}(");
            assert!(
                DISTRIBUTION_EXAMPLES
                    .iter()
                    .any(|(formula, _)| formula.starts_with(&call)),
                "{name} has no example"
            );
        }
    }
}
