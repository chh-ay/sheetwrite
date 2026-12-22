//! The masses and tails that the statistical functions share, for arguments of
//! any size.
//!
//! Everything rests on two small quantities. Written with them, a mass is the
//! exponential of a sum whose terms don't cancel, so it keeps its digits where
//! differences of log-gammas lose them:
//! - [`stirling_error`]: what Stirling's formula leaves out of `ln n!`;
//! - [`log_excess`]: `x - ln(1 + x)`, how far a ratio is from its expected
//!   value.
//!
//! C. Loader, "Fast and Accurate Computation of Binomial Probabilities" (2000).

const RELATIVE_TOLERANCE: f64 = 4.0 * f64::EPSILON;
const CONTINUED_FRACTION_FLOOR: f64 = 1e-300;
const TWO_PI: f64 = std::f64::consts::TAU;

/// From this shape on, tails are integrated. Below it, their series and
/// continued fractions converge within a few hundred steps.
const INTEGRATED_SHAPE: f64 = 2000.0;

/// Both tails of a distribution at one point. The smaller one is calculated,
/// the other is 1 minus it, so a tiny tail keeps its digits.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tails {
    pub(super) lower: f64,
    pub(super) upper: f64,
}

impl Tails {
    const START: Self = Self {
        lower: 0.0,
        upper: 1.0,
    };
    const END: Self = Self {
        lower: 1.0,
        upper: 0.0,
    };

    fn from_lower(lower: f64) -> Self {
        let lower = lower.clamp(0.0, 1.0);
        Self {
            lower,
            upper: 1.0 - lower,
        }
    }

    fn from_upper(upper: f64) -> Self {
        Self::from_lower(upper).swapped()
    }

    const fn swapped(self) -> Self {
        Self {
            lower: self.upper,
            upper: self.lower,
        }
    }
}

/// `ln n! - ln(sqrt(2 pi n) (n/e)^n)`, for any `n` above zero.
pub(super) fn stirling_error(n: f64) -> f64 {
    const SERIES_START: f64 = 16.0;
    /// For 0.5, 1, 1.5 and so on: whole counts, and half the degrees of
    /// freedom.
    const HALVES: [f64; 32] = [
        0.15342640972002736,
        0.08106146679532726,
        0.05481412105191765,
        0.0413406959554093,
        0.03316287351993629,
        0.02767792568499834,
        0.023746163656297496,
        0.020790672103765093,
        0.018488450532673187,
        0.016644691189821193,
        0.015134973221917378,
        0.013876128823070748,
        0.012810465242920227,
        0.01189670994589177,
        0.011104559758206917,
        0.010411265261972096,
        0.009799416126158804,
        0.009255462182712733,
        0.008768700134139386,
        0.00833056343336287,
        0.00793411456431402,
        0.007573675487951841,
        0.007244554301320383,
        0.00694284010720953,
        0.006665247032707682,
        0.006408994188004207,
        0.006171712263039458,
        0.0059513701127588475,
        0.0057462165130101155,
        0.005554733551962801,
        0.005375599032926835,
        0.0052076559196096404,
    ];
    if n <= SERIES_START && n >= 0.5 && (n * 2.0).fract() == 0.0 {
        return HALVES[(n * 2.0) as usize - 1];
    }
    let mut shifted = n;
    let mut below = 0.0;
    while shifted < SERIES_START {
        below += (shifted + 0.5) * (1.0 / shifted).ln_1p() - 1.0;
        shifted += 1.0;
    }
    let square = shifted * shifted;
    let series = (1.0 / 12.0
        - (1.0 / 360.0
            - (1.0 / 1260.0
                - (1.0 / 1680.0 - (1.0 / 1188.0 - 691.0 / 360_360.0 / square) / square) / square)
                / square)
            / square)
        / shifted;
    series + below
}

/// Up to here from zero, `x - ln(1 + x)` loses digits by cancellation.
const NEAR: f64 = 0.2;

/// `x - ln(1 + x)`, without cancellation around zero.
fn log_excess(x: f64) -> f64 {
    if x.abs() >= NEAR {
        return x - x.ln_1p();
    }
    // ln(1 + x) = 2 atanh(x / (2 + x)).
    let ratio = x / (2.0 + x);
    let square = ratio * ratio;
    let mut power = 2.0 * ratio * square;
    let mut sum = x * ratio;
    let mut divisor = 3.0;
    loop {
        let next = sum - power / divisor;
        if next == sum {
            return sum;
        }
        sum = next;
        power *= square;
        divisor += 2.0;
    }
}

/// How unlikely `count` is where `mean`, `difference` more, is expected, as an
/// exponent: `count ln(count / mean) + mean - count`.
fn deviance(count: f64, mean: f64, difference: f64) -> f64 {
    if difference.abs() < NEAR * count {
        count * log_excess(difference / count)
    } else {
        difference - count * (mean / count).ln()
    }
}

/// `mean^count e^-mean / count!`, for any `count` of zero or more.
pub(super) fn poisson_mass(count: f64, mean: f64) -> f64 {
    if count == 0.0 {
        return (-mean).exp();
    }
    if mean == 0.0 {
        return 0.0;
    }
    (-stirling_error(count) - deviance(count, mean, mean - count)).exp() / (TWO_PI * count).sqrt()
}

/// The probability of `successes` and `failures` in as many trials, where one
/// has probability `success` and the other `failure`, which is 1 minus it.
pub(super) fn binomial_mass(successes: f64, failures: f64, success: f64, failure: f64) -> f64 {
    let trials = successes + failures;
    if successes == 0.0 {
        return certain_mass(trials, success, failure);
    }
    if failures == 0.0 {
        return certain_mass(trials, failure, success);
    }
    if success == 0.0 || failure == 0.0 {
        return 0.0;
    }
    let excess = expected_excess(successes, failures, success, failure);
    (stirling_error(trials)
        - stirling_error(successes)
        - stirling_error(failures)
        - deviance(successes, trials * success, excess)
        - deviance(failures, trials * failure, -excess))
    .exp()
        * (trials / (TWO_PI * successes * failures)).sqrt()
}

/// How many more successes are expected than there are. The smaller
/// probability has the more exact digits.
fn expected_excess(successes: f64, failures: f64, success: f64, failure: f64) -> f64 {
    let trials = successes + failures;
    if success < failure {
        trials * success - successes
    } else {
        failures - trials * failure
    }
}

/// `failure^trials`, from the smaller of the two probabilities.
fn certain_mass(trials: f64, success: f64, failure: f64) -> f64 {
    if success < 0.5 {
        (trials * (-success).ln_1p()).exp()
    } else {
        failure.powf(trials)
    }
}

/// The gamma distribution's tails at `point`, with scale 1.
pub(super) fn gamma_tails(shape: f64, point: f64) -> Tails {
    if point <= 0.0 {
        return Tails::START;
    }
    if point.is_infinite() {
        return Tails::END;
    }
    if shape >= INTEGRATED_SHAPE {
        return integrated_gamma_tails(shape, point);
    }
    let factor = shape * poisson_mass(shape, point);
    if point < shape + 1.0 {
        Tails::from_lower(factor * gamma_series(shape, point))
    } else {
        Tails::from_upper(factor * gamma_fraction(shape, point))
    }
}

fn gamma_series(shape: f64, point: f64) -> f64 {
    let mut term = 1.0 / shape;
    let mut sum = term;
    let mut divisor = shape;
    while term > sum * RELATIVE_TOLERANCE {
        divisor += 1.0;
        term *= point / divisor;
        sum += term;
    }
    sum
}

/// The continued fraction of the upper tail, by Lentz's method.
fn gamma_fraction(shape: f64, point: f64) -> f64 {
    let mut denominator = point + 1.0 - shape;
    let mut forward = 1.0 / CONTINUED_FRACTION_FLOOR;
    let mut reciprocal = 1.0 / away_from_zero(denominator);
    let mut fraction = reciprocal;
    let mut index = 1.0;
    loop {
        let coefficient = -index * (index - shape);
        denominator += 2.0;
        reciprocal = 1.0 / away_from_zero(coefficient * reciprocal + denominator);
        forward = away_from_zero(denominator + coefficient / forward);
        let change = reciprocal * forward;
        fraction *= change;
        if !((change - 1.0).abs() > RELATIVE_TOLERANCE) {
            return fraction;
        }
        index += 1.0;
    }
}

fn away_from_zero(value: f64) -> f64 {
    if value.abs() < CONTINUED_FRACTION_FLOOR {
        CONTINUED_FRACTION_FLOOR.copysign(value)
    } else {
        value
    }
}

/// With `t = shape (1 + x)`, the density is `exp(-shape log_excess(x))` times
/// a constant and `dx / (1 + x)`.
fn integrated_gamma_tails(shape: f64, point: f64) -> Tails {
    let start = (point - shape) / shape;
    let constant = (-stirling_error(shape)).exp() * (shape / TWO_PI).sqrt();
    let tail = constant
        * integrate_tail(
            start,
            shape.sqrt().recip(),
            shape * log_excess(start),
            -1.0,
            |x| (-shape * log_excess(x)).exp() / (1.0 + x),
        );
    if start < 0.0 {
        Tails::from_lower(tail)
    } else {
        Tails::from_upper(tail)
    }
}

/// The beta distribution's tails at `point`; `complement` is 1 minus it,
/// apart because the caller often knows it to more digits.
pub(super) fn beta_tails(alpha: f64, beta: f64, point: f64, complement: f64) -> Tails {
    if point <= 0.0 {
        return Tails::START;
    }
    if complement <= 0.0 {
        return Tails::END;
    }
    if alpha.min(beta) >= INTEGRATED_SHAPE {
        return integrated_beta_tails(alpha, beta, point, complement);
    }
    // point^alpha complement^beta / B(alpha, beta).
    let factor = binomial_mass(alpha, beta, point, complement) * (alpha / (alpha + beta)) * beta;
    if point < (alpha + 1.0) / (alpha + beta + 2.0) {
        Tails::from_lower(factor * beta_fraction(point, alpha, beta) / alpha)
    } else {
        Tails::from_upper(factor * beta_fraction(complement, beta, alpha) / beta)
    }
}

/// The continued fraction of the lower tail, by Lentz's method.
fn beta_fraction(point: f64, alpha: f64, beta: f64) -> f64 {
    let total = alpha + beta;
    let mut forward = 1.0;
    let mut reciprocal = 1.0 / away_from_zero(1.0 - total * point / (alpha + 1.0));
    let mut fraction = reciprocal;
    let mut step = 1.0;
    loop {
        let twice = 2.0 * step;
        let mut change = 1.0;
        for coefficient in [
            step * (beta - step) * point / ((alpha + twice - 1.0) * (alpha + twice)),
            -(alpha + step) * (total + step) * point / ((alpha + twice) * (alpha + twice + 1.0)),
        ] {
            reciprocal = 1.0 / away_from_zero(1.0 + coefficient * reciprocal);
            forward = away_from_zero(1.0 + coefficient / forward);
            change = reciprocal * forward;
            fraction *= change;
        }
        if !((change - 1.0).abs() > RELATIVE_TOLERANCE) {
            return fraction;
        }
        step += 1.0;
    }
}

/// With `t = mean + x`, the density is the exponential of two
/// [`log_excess`] terms, because their linear parts cancel.
fn integrated_beta_tails(alpha: f64, beta: f64, point: f64, complement: f64) -> Tails {
    let total = alpha + beta;
    let mean = alpha / total;
    let rest = beta / total;
    let start = expected_excess(alpha, beta, point, complement) / total;
    let exponent = |x: f64| alpha * log_excess(x / mean) + beta * log_excess(-x / rest);
    let constant = (stirling_error(total) - stirling_error(alpha) - stirling_error(beta)).exp()
        * (mean * beta / TWO_PI).sqrt();
    let deviation = (mean * rest / total).sqrt();
    let edge = if start < 0.0 { -mean } else { rest };
    let tail = constant
        * integrate_tail(start, deviation, exponent(start), edge, |x| {
            (-exponent(x)).exp() / ((mean + x) * (rest - x))
        });
    if start < 0.0 {
        Tails::from_lower(tail)
    } else {
        Tails::from_upper(tail)
    }
}

/// Integrates `density` from `start` away from zero, where it has its peak
/// and a spread of `deviation`, until it is negligible or `edge` is reached.
/// `exponent` is minus the logarithm of the density at `start`.
fn integrate_tail(
    start: f64,
    deviation: f64,
    exponent: f64,
    edge: f64,
    density: impl Fn(f64) -> f64,
) -> f64 {
    /// Where the density has fallen by e^-45, seen from `start`.
    const NEGLIGIBLE: f64 = 90.0;
    const PANELS: usize = 4;
    /// e to minus this rounds to zero.
    const LARGEST_EXPONENT: f64 = 746.0;
    /// Gauss-Legendre nodes and weights of order 16.
    const NODES: [(f64, f64); 8] = [
        (0.09501250983763744, 0.1894506104550685),
        (0.2816035507792589, 0.1826034150449236),
        (0.45801677765722737, 0.16915651939500254),
        (0.6178762444026438, 0.14959598881657674),
        (0.755404408355003, 0.12462897125553388),
        (0.8656312023878318, 0.09515851168249279),
        (0.9445750230732326, 0.062253523938647894),
        (0.9894009349916499, 0.027152459411754096),
    ];
    if exponent > LARGEST_EXPONENT {
        return 0.0;
    }
    let steepness = (2.0 * exponent).sqrt();
    // sqrt(s^2 + n) - s, without cancellation.
    let length = deviation * NEGLIGIBLE / ((steepness * steepness + NEGLIGIBLE).sqrt() + steepness);
    let length = if start < 0.0 {
        -length.min(start - edge)
    } else if edge > start {
        length.min(edge - start)
    } else {
        length
    };
    let half = length / (2 * PANELS) as f64;
    let mut sum = 0.0;
    for panel in 0..PANELS {
        let middle = start + half * (2 * panel + 1) as f64;
        for (node, weight) in NODES {
            sum += weight * (density(middle - half * node) + density(middle + half * node));
        }
    }
    sum * half.abs()
}

/// The density of Student's t distribution at `point`.
pub(super) fn student_density(point: f64, degrees: f64) -> f64 {
    let half = degrees / 2.0;
    (stirling_error(half + 0.5)
        - stirling_error(half)
        - half * log_excess(0.5 / half)
        - (half + 0.5) * (point * point / degrees).ln_1p())
    .exp()
        / TWO_PI.sqrt()
}
