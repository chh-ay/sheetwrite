//! The season length FORECAST.ETS.SEASONALITY reports, and FORECAST.ETS uses
//! when its seasonality is 1, as Excel finds it (verified against Excel on
//! random and designed series; see the family's documentation):
//!
//! 1. The last points of the series (all of them, up to 175,680, or a power
//!    of two from 2,049 on) less their least-squares line, as residuals and
//!    standardized.
//! 2. A short stage reads the residuals' periodogram: its strongest bin
//!    counts when it stands out from the second strongest (short periods) or
//!    from the mean by 2.5 standard deviations (longer ones).
//! 3. A long stage reads the standardized periodogram's strong bins and
//!    looks for a peak of the autocorrelation around each one's period (or
//!    around twice it), keeping peaks with autocorrelation 0.45 or more.
//! 4. The two stages' periods are arbitrated by their amplitudes.

use super::model::slope;
use crate::convert::{div_floor, excel_integer, f64_from_usize};
use core::f64::consts::PI;

/// The longest window analysed, and the length from which it is cut to a
/// power of two.
const LONGEST_WINDOW: usize = 175_680;
const POWER_OF_TWO_FROM: usize = 2_049;
/// A period from this length on counts as none.
const LONGEST_PERIOD: usize = 8_785;
/// The periodogram tapers this share of the series at each end.
const TAPER_SHARE: f64 = 0.1;
/// The periodogram's powers are divided by this share of the count.
const POWER_SCALE: f64 = 0.875;
/// A standardized series whose mean exceeds this is centered again.
const CENTERING_LIMIT: f64 = 3e-7;
/// Periods after the first bin are read slightly below `1/f`.
const PERIOD_NUDGE: f64 = 3e-7;
/// A long short-stage period must stand this many deviations above the mean.
const SHORT_SIGMAS: f64 = 2.5;
/// A season repeats at least this many times in the window.
const REPEATS: f64 = 2.5;
/// A long-stage peak needs at least this autocorrelation.
const ACF_FLOOR: f64 = 0.45;
/// A bin is strong when its power exceeds both neighbors' this many times.
const STRONG_RATIO: f64 = 4.0;
/// The long stage keeps this many of its strongest candidates.
const TOP_CANDIDATES: usize = 3;
/// Pool entries further than this power ratio apart are out of reach.
const REACH_RATIO: f64 = 2.0;
/// A broad peak needs at least this many lags in its range.
const SMALLEST_RANGE: usize = 5;
/// The split points of a broad peak are at most this many.
const SPLIT_STEPS: usize = 100;
/// The periodogram is only scored from this length on.
const SHORTEST_SERIES: usize = 4;

/// The detected season length of `full_series`, or 0 for none.
pub(super) fn seasonality(full_series: &[f64]) -> usize {
    let mut count = full_series.len().min(LONGEST_WINDOW);
    if count >= POWER_OF_TWO_FROM {
        count = 1 << (usize::BITS - 1 - count.leading_zeros());
    }
    let values = full_series
        .get(full_series.len() - count..)
        .unwrap_or_default();
    if count < 2 {
        return 0;
    }
    let Detrended {
        residuals,
        standardized,
    } = detrended(values);
    let short = if count >= SHORTEST_SERIES {
        short_stage(&Periodogram::new(&residuals))
    } else {
        Short {
            period: 1,
            power: 0.0,
        }
    };
    let long = if count >= SHORTEST_SERIES {
        long_stage(
            &Periodogram::new(&standardized),
            &autocorrelation(&standardized),
            short,
        )
    } else {
        1
    };
    let result = if long == 1 {
        short.period
    } else if short.period == 1 || long > 5 || count < 2 * short.period {
        long
    } else if amplitude(values, short.period) > amplitude(values, long) {
        short.period
    } else {
        long
    };
    if result <= 1 || result >= LONGEST_PERIOD {
        0
    } else {
        result
    }
}

/// `numerator / denominator`, or 0 when the denominator is 0.
fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator == 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

/// `value` rounded half away from zero to a whole number, as a count.
fn whole(value: f64) -> usize {
    excel_integer(value.round())
        .ok()
        .and_then(|number| usize::try_from(number).ok())
        .unwrap_or(0)
}

/// A window less its least-squares line, and the same residuals standardized.
#[derive(Debug)]
struct Detrended {
    residuals: Vec<f64>,
    standardized: Vec<f64>,
}

fn detrended(values: &[f64]) -> Detrended {
    let count = f64_from_usize(values.len());
    let trend = slope(values);
    let mut sum = 0.0;
    for value in values {
        sum += value;
    }
    let intercept = sum / count - trend * (count + 1.0) / 2.0;
    let residuals: Vec<f64> = values
        .iter()
        .enumerate()
        .map(|(index, value)| value + -(f64_from_usize(index + 1) * trend + intercept))
        .collect();
    let mut residual_sum = 0.0;
    let mut squares = 0.0;
    for residual in &residuals {
        residual_sum += residual;
        squares += residual * residual;
    }
    let mean = residual_sum / count;
    let variance = squares / (count - 1.0) - mean * mean;
    let deviation = if variance > 0.0 { variance.sqrt() } else { 0.0 };
    let standardized = if deviation == 0.0 {
        residuals.clone()
    } else {
        residuals
            .iter()
            .map(|residual| (residual - mean) / deviation)
            .collect()
    };
    Detrended {
        residuals,
        standardized,
    }
}

/// A complex number as the transform uses it.
#[derive(Clone, Copy, Debug)]
struct Complex {
    real: f64,
    imaginary: f64,
}

/// The discrete Fourier transform of `values`: radix 2 for powers of two,
/// directly otherwise.
fn transform(values: &[f64]) -> Vec<Complex> {
    let count = values.len();
    if count.is_power_of_two() {
        let mut data: Vec<Complex> = values
            .iter()
            .map(|&real| Complex {
                real,
                imaginary: 0.0,
            })
            .collect();
        fast_transform(&mut data);
        return data;
    }
    (0..count)
        .map(|step| {
            let increment = 2.0 * PI * f64_from_usize(step) / f64_from_usize(count);
            let mut angle: f64 = 0.0;
            let mut real = 0.0;
            let mut imaginary = 0.0;
            for value in values {
                real += value * angle.cos();
                imaginary -= value * angle.sin();
                angle += increment;
            }
            Complex { real, imaginary }
        })
        .collect()
}

/// An in-place radix-2 decimation-in-time transform (forward, unscaled) of
/// a power-of-two length, with the sine-based twiddle recurrence.
fn fast_transform(data: &mut [Complex]) {
    let count = data.len();
    let mut target = 0;
    for index in 0..count {
        if index < target {
            data.swap(index, target);
        }
        let mut bit = count >> 1;
        while bit >= 1 && target & bit != 0 {
            target ^= bit;
            bit >>= 1;
        }
        target |= bit;
    }
    let mut length = 2;
    while length <= count {
        let angle = -2.0 * PI / f64_from_usize(length);
        let half_sine = (0.5 * angle).sin();
        let step_real = -2.0 * half_sine * half_sine;
        let step_imaginary = angle.sin();
        let mut twiddle_real = 1.0;
        let mut twiddle_imaginary = 0.0;
        for offset in 0..length / 2 {
            let mut start = offset;
            while start < count {
                let partner = start + length / 2;
                let odd = data[partner];
                let product = Complex {
                    real: twiddle_real * odd.real - twiddle_imaginary * odd.imaginary,
                    imaginary: twiddle_real * odd.imaginary + twiddle_imaginary * odd.real,
                };
                let even = data[start];
                data[partner] = Complex {
                    real: even.real - product.real,
                    imaginary: even.imaginary - product.imaginary,
                };
                data[start] = Complex {
                    real: even.real + product.real,
                    imaginary: even.imaginary + product.imaginary,
                };
                start += length;
            }
            let previous = twiddle_real;
            twiddle_real += previous * step_real - twiddle_imaginary * step_imaginary;
            twiddle_imaginary += twiddle_imaginary * step_real + previous * step_imaginary;
        }
        length <<= 1;
    }
}

/// The powers of a series' bins 1 to `count / 2` after the series is
/// centered, its line removed again and its ends tapered.
#[derive(Debug)]
struct Periodogram {
    count: usize,
    powers: Vec<f64>,
    mean: f64,
    deviation: f64,
}

impl Periodogram {
    fn new(values: &[f64]) -> Self {
        let count = values.len();
        let size = f64_from_usize(count);
        let half = count.div_ceil(2);
        let position = |index: usize| f64_from_usize(index + 1) - f64_from_usize(half);
        let mut sum = 0.0;
        let mut weighted = 0.0;
        for (index, value) in values.iter().enumerate() {
            sum += value;
            weighted += value * position(index);
        }
        let mean = sum / size;
        let count_u32 = u32::try_from(count).unwrap_or(u32::MAX);
        let squares_less_one = f64::from(count_u32.wrapping_mul(count_u32).wrapping_sub(1));
        let line = weighted / (2.0 * size * squares_less_one / 24.0);
        let mut levelled: Vec<f64> = values
            .iter()
            .enumerate()
            .map(|(index, value)| value + -(position(index) * line + mean))
            .collect();
        let taper = whole((TAPER_SHARE * size).floor());
        for index in 0..taper {
            let weight = 0.5
                * (1.0
                    + -(f64_from_usize(2 * index + 1) * PI / (2.0 * f64_from_usize(taper))).cos());
            levelled[index] *= weight;
            levelled[count - 1 - index] *= weight;
        }
        let spectrum = transform(&levelled);
        let powers: Vec<f64> = spectrum
            .iter()
            .skip(1)
            .take(div_floor(count, 2))
            .map(|bin| {
                let magnitude = bin.real * bin.real + bin.imaginary * bin.imaginary;
                magnitude / (POWER_SCALE * size)
            })
            .collect();
        let bins = f64_from_usize(powers.len());
        let mut power_sum = 0.0;
        let mut power_squares = 0.0;
        for power in &powers {
            power_sum += power;
            power_squares += power * power;
        }
        let power_mean = ratio(power_sum, bins);
        let variance = if count >= SHORTEST_SERIES && powers.len() > 1 {
            power_squares / (bins - 1.0) - power_mean * power_mean
        } else {
            0.0
        };
        Self {
            count,
            powers,
            mean: power_mean,
            deviation: if variance > 0.0 { variance.sqrt() } else { 0.0 },
        }
    }

    /// The period of bin `index` (0 for bin 1): `count / bin`, rounded.
    fn period(&self, index: usize, nudged: bool) -> usize {
        let frequency = f64_from_usize(index + 1) / f64_from_usize(self.count);
        let period = 1.0 / frequency;
        whole(if nudged {
            period - PERIOD_NUDGE
        } else {
            period
        })
    }

    /// The power a period found in the long stage carries: that of the bin
    /// whose frequency `bin / count` is nearest `1 / period`, the lower bin on
    /// an exact tie.
    fn period_power(&self, period: usize) -> f64 {
        let frequency = 1.0 / f64_from_usize(period);
        let size = f64_from_usize(self.count);
        let mut nearest = 0.0;
        let mut nearest_gap = f64::INFINITY;
        for (index, &power) in self.powers.iter().enumerate() {
            let gap = (f64_from_usize(index + 1) / size - frequency).abs();
            if gap < nearest_gap {
                nearest = power;
                nearest_gap = gap;
            }
        }
        nearest
    }
}

/// The autocorrelation of `standardized` at lags 0 to `count - 1`, each lag's
/// products averaged over its pairs, through transforms of the series
/// padded to a power of two.
fn autocorrelation(standardized: &[f64]) -> Vec<f64> {
    let count = standardized.len();
    let size = f64_from_usize(count);
    let length = if count.is_power_of_two() {
        2 * count
    } else {
        let mut halvings = 0;
        let mut remaining = count;
        while remaining > 3 {
            remaining >>= 1;
            halvings += 1;
        }
        8 << halvings
    };
    let mean = standardized.iter().fold(0.0, |sum, value| sum + value) / size;
    let mut padded = vec![0.0; length];
    for (slot, value) in padded.iter_mut().zip(standardized) {
        *slot = if mean > CENTERING_LIMIT {
            value - mean
        } else {
            *value
        };
    }
    let mut ones = vec![0.0; length];
    for slot in ones.iter_mut().take(count) {
        *slot = 1.0;
    }
    let raw = circular_correlation(&padded);
    let counts = circular_correlation(&ones);
    let base = (raw[0] / counts[0]) / size;
    let mut correlations = Vec::with_capacity(count);
    correlations.push(1.0);
    for lag in 1..count {
        correlations.push(ratio(ratio(raw[lag] / size, counts[lag]), base));
    }
    correlations
}

/// The inverse transform of the squared magnitudes of `values`' transform.
fn circular_correlation(values: &[f64]) -> Vec<f64> {
    let mut data: Vec<Complex> = values
        .iter()
        .map(|&real| Complex {
            real,
            imaginary: 0.0,
        })
        .collect();
    fast_transform(&mut data);
    for bin in &mut data {
        *bin = Complex {
            real: bin.real * bin.real + bin.imaginary * bin.imaginary,
            imaginary: 0.0,
        };
    }
    fast_transform(&mut data);
    let length = f64_from_usize(data.len());
    data.iter().map(|bin| bin.real / length).collect()
}

/// The short stage's period (1 for none) and its bin's power.
#[derive(Clone, Copy, Debug)]
struct Short {
    period: usize,
    power: f64,
}

fn short_stage(periodogram: &Periodogram) -> Short {
    let count = periodogram.count;
    let size = f64_from_usize(count);
    let mut best = f64::NEG_INFINITY;
    let mut second = f64::NEG_INFINITY;
    let mut period = 1;
    for (index, &power) in periodogram.powers.iter().enumerate() {
        if power > best {
            second = best;
            best = power;
            period = periodogram.period(index, index > 0);
        } else if power > second {
            second = power;
        }
    }
    let cap = if 2 * count < 25 {
        div_floor(2 * count, 5)
    } else {
        5
    };
    let accepted = if (2..=cap).contains(&period) {
        ratio(best, second) > 2.0 - 3.0 / size && best > periodogram.mean
    } else {
        best > periodogram.mean + SHORT_SIGMAS * periodogram.deviation
            && REPEATS * f64_from_usize(period) <= size
    };
    Short {
        period: if accepted { period } else { 1 },
        power: best,
    }
}

/// A point of a fitted line: a lag (or position) and its value.
#[derive(Clone, Copy, Debug)]
struct Point {
    position: f64,
    value: f64,
}

/// A least-squares line.
#[derive(Clone, Copy, Debug)]
struct Line {
    slope: f64,
    intercept: f64,
}

fn fitted_line(points: &[Point]) -> Line {
    let size = f64_from_usize(points.len());
    if points.len() < 2 {
        return Line {
            slope: 0.0,
            intercept: points.first().map_or(0.0, |point| point.value),
        };
    }
    let mean_position = points.iter().fold(0.0, |sum, point| sum + point.position) / size;
    let mean_value = points.iter().fold(0.0, |sum, point| sum + point.value) / size;
    let mut products = 0.0;
    let mut spread = 0.0;
    for point in points {
        products += (point.position - mean_position) * (point.value - mean_value);
        spread += (point.position - mean_position) * (point.position - mean_position);
    }
    let slope = ratio(products, spread);
    Line {
        slope,
        intercept: mean_value - slope * mean_position,
    }
}

fn mean_squared_residual(points: &[Point]) -> f64 {
    let line = fitted_line(points);
    let mut squares = 0.0;
    for point in points {
        let residual = point.value - (line.intercept + line.slope * point.position);
        squares += residual * residual;
    }
    squares / f64_from_usize(points.len())
}

/// Whether a line through `left` rises and one through `right` falls.
fn rises_then_falls(left: &[Point], right: &[Point]) -> bool {
    fitted_line(left).slope > 0.0 && fitted_line(right).slope < 0.0
}

/// The lags searched for a candidate period.
#[derive(Clone, Copy, Debug)]
struct LagRange {
    low: usize,
    high: usize,
}

fn lag_range(period: usize, count: usize) -> LagRange {
    let size = f64_from_usize(count);
    let repeats = size / f64_from_usize(period);
    let mut low = whole(size / (repeats + 1.0) - 1.0);
    let mut high = if repeats == 1.0 {
        count
    } else {
        whole(size / (repeats - 1.0) + 1.0)
    };
    if low < 4 {
        low = 3;
    }
    if high < 3 && low < 4 {
        high = 5;
    }
    if high > count {
        high = low;
    }
    let half = div_floor(period, 2);
    if half < high {
        low = low.max(half);
    }
    LagRange { low, high }
}

/// A scored peak: the period it reports.
#[derive(Clone, Copy, Debug)]
struct Peak {
    period: usize,
}

fn score_range(acf: &[f64], count: usize, range: LagRange, doubled: bool) -> Option<Peak> {
    let LagRange { low, high } = range;
    if high >= acf.len() || low > high {
        return None;
    }
    let mut best = low;
    for lag in low..=high {
        if acf[lag] > acf[best] {
            best = lag;
        }
    }
    let period = if doubled { div_floor(best, 2) } else { best };
    if REPEATS * f64_from_usize(period) > f64_from_usize(count) || best == low || best == high {
        return None;
    }
    let is_narrow = if doubled {
        (6..=11).contains(&best)
    } else {
        (3..=5).contains(&best)
    };
    let accepted = if is_narrow {
        is_narrow_peak(acf, best)
    } else {
        is_broad_peak(acf, count, range)
    };
    accepted.then_some(Peak { period })
}

/// A peak at lag 3 to 5 (6 to 11 doubled): rising into it, falling after.
fn is_narrow_peak(acf: &[f64], best: usize) -> bool {
    let width = if best == 5 { 4 } else { 2 };
    let point = |lag: usize| Point {
        position: f64_from_usize(lag),
        value: acf[lag],
    };
    let left: Vec<Point> = (best.saturating_sub(width)..=best).map(point).collect();
    let right: Vec<Point> = (best + 1..=best + width)
        .filter(|&lag| lag < acf.len())
        .map(point)
        .collect();
    rises_then_falls(&left, &right)
}

/// A broad peak: the range, levelled by the line through its flanks, splits
/// best (least summed mean squared residual) into a rising and a falling part.
fn is_broad_peak(acf: &[f64], count: usize, range: LagRange) -> bool {
    let LagRange { low, high } = range;
    if high - low + 1 < SMALLEST_RANGE {
        return false;
    }
    let flank_point = |(lag, &value): (usize, &f64)| Point {
        position: f64_from_usize(lag + 1),
        value,
    };
    let mut flank: Vec<Point> = acf
        .iter()
        .enumerate()
        .take(low)
        .skip(low.saturating_sub(3))
        .filter(|&(lag, _)| lag >= 2)
        .map(flank_point)
        .collect();
    flank.extend(
        acf.iter()
            .enumerate()
            .take(high + 2)
            .skip(high - 1)
            .filter(|&(lag, _)| lag < count)
            .map(flank_point),
    );
    let trend = if flank.len() >= 2 {
        fitted_line(&flank)
    } else {
        Line {
            slope: 0.0,
            intercept: 0.0,
        }
    };
    let levelled: Vec<Point> = (low..=high)
        .map(|lag| Point {
            position: f64_from_usize(lag - low),
            value: acf[lag] - (trend.intercept + trend.slope * f64_from_usize(lag)),
        })
        .collect();
    let span = high - low;
    if span < 4 {
        return false;
    }
    let step = (span - 3).div_ceil(SPLIT_STEPS);
    let mut accepted = false;
    let mut best_score = f64::INFINITY;
    let mut split = 2;
    while split < span - 1 {
        let left = &levelled[..=split];
        let right = &levelled[split..];
        let score = mean_squared_residual(left) + mean_squared_residual(right);
        if score < best_score {
            best_score = score;
            accepted = rises_then_falls(left, right);
        }
        split += step;
    }
    accepted
}

/// A period in the long stage's pool, with its bin power and autocorrelation.
#[derive(Clone, Copy, Debug)]
struct Entry {
    period: usize,
    power: f64,
    correlation: f64,
}

/// `entries` by power, descending; a short list keeps a selection sort's
/// order among equal powers.
fn by_power(entries: &mut [Entry]) {
    if entries.len() > 8 {
        entries.sort_by(|left, right| right.power.total_cmp(&left.power));
        return;
    }
    for end in (1..entries.len()).rev() {
        let mut weakest = 0;
        for index in 1..=end {
            if entries[index].power < entries[weakest].power {
                weakest = index;
            }
        }
        entries.swap(weakest, end);
    }
}

/// The standardized periodogram's candidates: the strongest few bins above
/// the mean, then every strong bin of another period.
fn long_candidates(periodogram: &Periodogram) -> Vec<Entry> {
    let count = periodogram.count;
    let powers = &periodogram.powers;
    let mut candidates = Vec::new();
    let mut strong = Vec::new();
    for (index, &power) in powers.iter().enumerate() {
        let period = periodogram.period(index, false);
        if power <= periodogram.mean || period < 4 || count <= 2 * period {
            continue;
        }
        let entry = Entry {
            period,
            power,
            correlation: 0.0,
        };
        candidates.push(entry);
        let earlier = index
            .checked_sub(1)
            .and_then(|previous| powers.get(previous));
        let later = powers.get(index + 1);
        if let (Some(&before), Some(&after)) = (earlier, later) {
            let is_strong = (before == 0.0 && after == 0.0)
                || (power > STRONG_RATIO * before && power > STRONG_RATIO * after);
            if is_strong {
                strong.push(entry);
            }
        }
    }
    by_power(&mut candidates);
    candidates.truncate(TOP_CANDIDATES);
    for entry in strong {
        if candidates.iter().all(|kept| kept.period != entry.period) {
            candidates.push(entry);
        }
    }
    candidates
}

/// The autocorrelation peaks found around the candidates' periods (or twice
/// them), one entry per period with its highest autocorrelation and the power
/// of its own bin.
fn scored_pool(periodogram: &Periodogram, acf: &[f64], candidates: &[Entry]) -> Vec<Entry> {
    let count = periodogram.count;
    let mut pool: Vec<Entry> = Vec::new();
    for candidate in candidates {
        let range = lag_range(candidate.period, count);
        let mut peak = score_range(acf, count, range, false);
        if peak.is_none() && 2 * range.high < count {
            let doubled = LagRange {
                low: 2 * range.low,
                high: 2 * range.high,
            };
            peak = score_range(acf, count, doubled, true);
        }
        let Some(Peak { period }) = peak else {
            continue;
        };
        let correlation = acf.get(period).copied().unwrap_or(0.0);
        if correlation < ACF_FLOOR {
            continue;
        }
        match pool.iter_mut().find(|entry| entry.period == period) {
            Some(entry) => entry.correlation = entry.correlation.max(correlation),
            None => pool.push(Entry {
                period,
                power: periodogram.period_power(period),
                correlation,
            }),
        }
    }
    pool
}

fn long_stage(periodogram: &Periodogram, acf: &[f64], short: Short) -> usize {
    let mut pool = scored_pool(periodogram, acf, &long_candidates(periodogram));
    if pool.len() <= 1 {
        return pool.first().map_or(1, |entry| entry.period);
    }
    if (2..=5).contains(&short.period) {
        let correlation = acf.get(short.period).copied().unwrap_or(0.0);
        match pool.iter_mut().find(|entry| entry.period == short.period) {
            Some(entry) => {
                entry.power = short.power;
                entry.correlation = correlation;
            }
            None => pool.push(Entry {
                period: short.period,
                power: short.power,
                correlation,
            }),
        }
    }
    by_power(&mut pool);
    let last = pool.len() - 1;
    let reach = (0..last)
        .find(|&index| ratio(pool[index].power, pool[index + 1].power) > REACH_RATIO)
        .unwrap_or(last);
    let mut chosen = pool[reach];
    for entry in pool[..reach].iter().rev() {
        if entry.correlation > chosen.correlation {
            chosen = *entry;
        }
    }
    chosen.period
}

/// The amplitude of the `period` component of the last whole periods of
/// `values`.
fn amplitude(values: &[f64], period: usize) -> f64 {
    let used = div_floor(values.len(), period) * period;
    let tail = values.get(values.len() - used..).unwrap_or_default();
    let mut real = 0.0;
    let mut imaginary = 0.0;
    for (index, value) in tail.iter().enumerate() {
        let angle = -2.0 * PI * f64_from_usize(index) / f64_from_usize(period);
        real += angle.cos() * value;
        imaginary += angle.sin() * value;
    }
    (real * real + imaginary * imaginary).sqrt() / f64_from_usize(used)
}
