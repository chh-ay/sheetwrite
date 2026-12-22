//! Probabilities of counts of any size.
//!
//! A mass is written as the exponential of a sum whose terms don't cancel, so
//! it keeps the digits that a difference of log-gammas loses. C. Loader, "Fast
//! and Accurate Computation of Binomial Probabilities" (2000).

/// `ln n!` less Stirling's formula for it, for a whole `count` above zero.
fn stirling_error(count: f64) -> f64 {
    /// For 1 to 15; the series is exact from 16 on.
    const SMALL: [f64; 15] = [
        0.081_061_466_795_327_26,
        0.041_340_695_955_409_29,
        0.027_677_925_684_998_34,
        0.020_790_672_103_765_09,
        0.016_644_691_189_821_19,
        0.013_876_128_823_070_75,
        0.011_896_709_945_891_77,
        0.010_411_265_261_972_09,
        0.009_255_462_182_712_733,
        0.008_330_563_433_362_87,
        0.007_573_675_487_951_841,
        0.006_942_840_107_209_53,
        0.006_408_994_188_004_207,
        0.005_951_370_112_758_848,
        0.005_554_733_551_962_801,
    ];

    if let Some(&error) = SMALL.get((count as usize).wrapping_sub(1)) {
        return error;
    }

    let square = count * count;
    let mut series = 691.0 / 360_360.0;
    for divisor in [1_188.0, 1_680.0, 1_260.0, 360.0, 12.0] {
        series = 1.0 / divisor - series / square;
    }

    series / count
}

/// `excess - ln(1 + excess)`, also exact where the two are nearly equal.
fn log_shortfall(excess: f64) -> f64 {
    const NEAR: f64 = 0.2;
    if excess.abs() >= NEAR {
        return excess - excess.ln_1p();
    }

    // ln(1 + x) = 2 atanh(x / (2 + x)). Each term is at most 1/81 of the one
    // before it, so this ends within ten of them.
    let ratio = excess / (2.0 + excess);
    let square = ratio * ratio;
    let mut power = 2.0 * ratio * square;
    let mut divisor = 3.0;
    let mut sum = excess * ratio;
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

/// How unlikely `count` is where `expected`, `difference` more, would be
/// usual: `count ln(count / expected) + expected - count`.
fn deviance(count: f64, expected: f64, difference: f64) -> f64 {
    let ratio = difference / count;
    if ratio.abs() < 0.5 {
        count * log_shortfall(ratio)
    } else {
        difference - count * (expected / count).ln()
    }
}

/// The probability of `successes` and `failures` in as many trials, where one
/// has the probability `success` and the other `failure`, 1 less it.
fn binomial_mass(successes: f64, failures: f64, success: f64, failure: f64) -> f64 {
    let trials = successes + failures;
    if successes == 0.0 {
        return repeated(failure, success, trials);
    }

    if failures == 0.0 {
        return repeated(success, failure, trials);
    }

    // The smaller probability has more exact digits.
    let missing = if success < failure {
        trials * success - successes
    } else {
        failures - trials * failure
    };
    let exponent = stirling_error(trials)
        - stirling_error(successes)
        - stirling_error(failures)
        - deviance(successes, trials * success, missing)
        - deviance(failures, trials * failure, -missing);

    exponent.exp() * (trials / (std::f64::consts::TAU * successes * failures)).sqrt()
}

/// `probability` to the power `count`; `other` is 1 less it.
fn repeated(probability: f64, other: f64, count: f64) -> f64 {
    if other < 0.5 {
        (count * (-other).ln_1p()).exp()
    } else {
        probability.powf(count)
    }
}

/// A sample from a population of which some are successes. All are whole
/// numbers, and neither the sample nor the successes are more than the
/// population.
#[derive(Clone, Copy)]
pub(in crate::eval::analysis) struct Hypergeometric {
    pub(in crate::eval::analysis) sample: f64,
    pub(in crate::eval::analysis) successes: f64,
    pub(in crate::eval::analysis) population: f64,
}

impl Hypergeometric {
    fn least(self) -> f64 {
        (self.sample + self.successes - self.population).max(0.0)
    }

    const fn most(self) -> f64 {
        self.sample.min(self.successes)
    }

    /// The probability of `count` successes in the sample.
    pub(in crate::eval::analysis) fn mass(self, count: f64) -> f64 {
        if count < self.least() || count > self.most() {
            return 0.0;
        }

        let Self {
            sample,
            successes,
            population,
        } = self;
        let share = sample / population;
        let rest = (population - sample) / population;
        let failures = population - successes;

        binomial_mass(count, successes - count, share, rest)
            * binomial_mass(sample - count, failures - (sample - count), share, rest)
            / binomial_mass(sample, population - sample, share, rest)
    }

    /// The probability of at most `count` successes in the sample.
    pub(in crate::eval::analysis) fn at_most(self, count: f64) -> f64 {
        if count < self.least() {
            return 0.0;
        }

        if count >= self.most() {
            return 1.0;
        }

        let likeliest =
            ((self.sample + 1.0) * (self.successes + 1.0) / (self.population + 2.0)).floor();
        if count <= likeliest {
            self.tail(count, -1.0)
        } else {
            1.0 - self.tail(count + 1.0, 1.0)
        }
    }

    /// The sum of the masses from `count` away from the likeliest one, until
    /// they no longer change it. The masses fall like a normal distribution's,
    /// so that is after some ten standard deviations: at most 120,000 masses
    /// for the largest population, 2^31.
    fn tail(self, count: f64, direction: f64) -> f64 {
        let Self {
            sample,
            successes,
            population,
        } = self;
        let other_failures = population - successes - sample;
        let mut at = count;
        let mut mass = self.mass(count);
        let mut sum = mass;
        loop {
            let next = at + direction;
            let (above, below) = if direction > 0.0 {
                (
                    (successes - at) * (sample - at),
                    next * (other_failures + next),
                )
            } else {
                (
                    at * (other_failures + at),
                    (successes - next) * (sample - next),
                )
            };
            // Past the last possible count `above` is 0.
            mass *= above / below;
            if sum + mass == sum {
                return sum;
            }

            sum += mass;
            at = next;
        }
    }
}
