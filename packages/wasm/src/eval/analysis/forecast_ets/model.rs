//! The additive Holt-Winters model in error-correction form, as Excel's
//! FORECAST.ETS functions fit it. Excel does not publish its method; each
//! rule here was inferred from Excel's own results (see the family's
//! module documentation).
//!
//! With one-step error `e = y - (level + trend + season)`, each point moves
//! the level by `trend + α·e`, the trend by `β·e` and its season by `γ·e`.
//! Excel picks α, β and γ from fixed candidate lists, scoring each on a
//! holdout split of the series, and starts from a least-squares state.

use crate::convert::{div_floor, excel_integer, f64_from_usize, rem_floor};

/// The smoothing weights of the level (α), the trend (β) and the seasons (γ).
#[derive(Clone, Copy, Debug)]
pub(super) struct Weights {
    pub(super) level: f64,
    pub(super) trend: f64,
    pub(super) season: f64,
}

const fn weights(level: f64, trend: f64, season: f64) -> Weights {
    Weights {
        level,
        trend,
        season,
    }
}

/// The weights Excel chooses among for a series without seasons, in its
/// order: of equally good weights, the earlier one wins.
const TREND_WEIGHTS: [Weights; 18] = [
    weights(0.9, 0.001, 0.0),
    weights(0.002, 0.001, 0.0),
    weights(0.1, 0.001, 0.0),
    weights(0.126, 0.001, 0.0),
    weights(0.25, 0.001, 0.0),
    weights(0.5, 0.001, 0.0),
    weights(0.75, 0.001, 0.0),
    weights(0.1, 0.099, 0.0),
    weights(0.25, 0.249, 0.0),
    weights(0.5, 0.499, 0.0),
    weights(0.75, 0.749, 0.0),
    weights(0.9, 0.899, 0.0),
    weights(0.5, 0.25, 0.0),
    weights(0.998, 0.099, 0.0),
    weights(0.998, 0.249, 0.0),
    weights(0.998, 0.499, 0.0),
    weights(0.998, 0.749, 0.0),
    weights(0.998, 0.899, 0.0),
];

/// The weights Excel chooses among for a seasonal series, in its order.
const SEASONAL_WEIGHTS: [Weights; 26] = [
    weights(0.751, 0.001, 0.001),
    weights(0.126, 0.001, 0.001),
    weights(0.251, 0.001, 0.001),
    weights(0.501, 0.001, 0.001),
    weights(0.002, 0.001, 0.125),
    weights(0.002, 0.001, 0.25),
    weights(0.002, 0.001, 0.5),
    weights(0.002, 0.001, 0.75),
    weights(0.251, 0.001, 0.25),
    weights(0.1, 0.001, 0.899),
    weights(0.25, 0.001, 0.749),
    weights(0.5, 0.001, 0.499),
    weights(0.75, 0.001, 0.249),
    weights(0.9, 0.001, 0.099),
    weights(0.1, 0.099, 0.899),
    weights(0.25, 0.249, 0.749),
    weights(0.5, 0.499, 0.499),
    weights(0.75, 0.749, 0.249),
    weights(0.9, 0.899, 0.099),
    weights(0.998, 0.099, 0.001),
    weights(0.998, 0.249, 0.001),
    weights(0.998, 0.499, 0.001),
    weights(0.998, 0.749, 0.001),
    weights(0.998, 0.899, 0.001),
    weights(0.501, 0.5, 0.001),
    weights(0.5, 0.25, 0.25),
];

/// What FORECAST.ETS.STAT shows for γ when the model has no seasons: the
/// spacing of doubles at 1.
pub(super) const NO_SEASON_WEIGHT: f64 = f64::EPSILON;

/// A series shorter than this is extended along its least-squares line
/// before the model without seasons starts from it.
const SHORTEST_TREND_SERIES: usize = 7;

/// The variance sum is added term by term up to this horizon, as Excel
/// adds it; beyond it a closed form keeps the work bounded.
const LONGEST_SUMMED_HORIZON: f64 = 16_777_216.0;

/// The level and trend while the recursion runs.
#[derive(Clone, Copy, Debug)]
struct State {
    level: f64,
    trend: f64,
}

/// The state before the first point, with one seasonal state per season.
#[derive(Debug)]
struct Start {
    state: State,
    seasons: Vec<f64>,
}

/// A fitted model: its weights and its state after the last point.
#[derive(Debug)]
pub(super) struct Fit {
    weights: Weights,
    /// The seasonal period, or 1 for the model without seasons.
    period: usize,
    seasonal: bool,
    state: State,
    seasons: Vec<f64>,
    /// The one-step forecast of each point of the series.
    forecasts: Vec<f64>,
}

/// The accuracy measures FORECAST.ETS.STAT shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Accuracy {
    pub(super) mase: f64,
    pub(super) smape: f64,
    pub(super) mae: f64,
    pub(super) rmse: f64,
}

impl Fit {
    /// Fits `series` (at least two points) with the seasonal `period`, or
    /// without seasons for a period below 2. Excel fits seasons only when
    /// `10·(period + 1) ≤ 7·count`.
    pub(super) fn new(series: &[f64], period: usize) -> Self {
        let seasonal = period >= 2
            && period.saturating_add(1).saturating_mul(10) <= series.len().saturating_mul(7);
        let extended = if seasonal {
            extend_seasonal(series, period)
        } else {
            extend_trend(series)
        };
        let start = if seasonal {
            seasonal_start(&extended, period)
        } else {
            trend_start(&extended)
        };
        let candidates: &[Weights] = if seasonal {
            &SEASONAL_WEIGHTS
        } else {
            &TREND_WEIGHTS
        };
        let weights = choose_weights(&extended, &start, candidates, seasonal);
        let mut state = start.state;
        let mut seasons = start.seasons;
        let mut forecasts = Vec::with_capacity(series.len());
        smooth_recording(series, weights, &mut state, &mut seasons, &mut forecasts);
        Self {
            weights,
            period: if seasonal { period } else { 1 },
            seasonal,
            state,
            seasons,
            forecasts,
        }
    }

    /// The weights as FORECAST.ETS.STAT shows them.
    pub(super) const fn shown_weights(&self) -> Weights {
        Weights {
            level: self.weights.level,
            trend: self.weights.trend,
            season: if self.seasonal {
                self.weights.season
            } else {
                NO_SEASON_WEIGHT
            },
        }
    }

    /// The forecast `horizon` steps after the last point: on the line
    /// between the whole steps around it when it is fractional, and back
    /// from the last state when it is not positive. The caller keeps the
    /// horizon's magnitude below 2^31.
    pub(super) fn forecast(&self, horizon: f64) -> f64 {
        let whole = horizon.trunc();
        let below = self.whole_forecast(whole);
        let fraction = horizon - whole;
        if fraction == 0.0 {
            return below;
        }
        below + fraction * (self.whole_forecast(whole + 1.0) - below)
    }

    fn whole_forecast(&self, horizon: f64) -> f64 {
        let steps = excel_integer(horizon).unwrap_or(0);
        let count = i64::try_from(self.forecasts.len()).unwrap_or(i64::MAX);
        let period = i64::try_from(self.period).unwrap_or(1).max(1);
        let season = count
            .saturating_add(steps)
            .saturating_sub(1)
            .rem_euclid(period);
        let seasonal = usize::try_from(season)
            .ok()
            .and_then(|index| self.seasons.get(index))
            .copied()
            .unwrap_or(0.0);
        self.state.level + horizon * self.state.trend + seasonal
    }

    /// The half-width of the prediction interval at `horizon` (positive)
    /// for confidence `level` in [0, 1).
    pub(super) fn interval(&self, series: &[f64], horizon: f64, level: f64) -> f64 {
        if level == 0.0 {
            return 0.0;
        }
        let mut squares = 0.0;
        for (value, forecast) in series.iter().zip(&self.forecasts) {
            let error = value - forecast;
            squares += error * error;
        }
        let deviation = (squares / f64_from_usize(series.len())).sqrt();
        normal_quantile((1.0 + level) / 2.0) * deviation * self.variance(horizon).sqrt()
    }

    /// The forecast variance in units of the one-step variance: at whole
    /// horizon `k`, `1 + Σ_{j<k} (α + j·β + γ·[j is a whole period])²`
    /// (0 at `k = 0`), and on the line between whole horizons between them.
    fn variance(&self, horizon: f64) -> f64 {
        let whole = horizon.trunc();
        let fraction = horizon - whole;
        let (below, above) = variance_sums(self.weights, self.period, whole);
        let at_below = if whole == 0.0 { 0.0 } else { 1.0 + below };
        at_below + fraction * ((1.0 + above) - at_below)
    }

    /// MASE, SMAPE, MAE and RMSE of the one-step forecasts over the holdout
    /// points Excel sets aside, or over every point of a short series.
    pub(super) fn accuracy(&self, series: &[f64]) -> Accuracy {
        let count = series.len();
        let test = test_size(count);
        let training = count - test;
        let window = if test > 0 { training } else { 0 };
        let mut absolute = 0.0;
        let mut squares = 0.0;
        let mut relative = 0.0;
        for (value, forecast) in series.iter().zip(&self.forecasts).skip(window) {
            let error = value - forecast;
            absolute += error.abs();
            squares += error * error;
            let scale = value.abs() + forecast.abs();
            relative += if scale > 0.0 {
                2.0 * error.abs() / scale
            } else {
                0.0
            };
        }
        let size = f64_from_usize(count - window);
        let mae = absolute / size;
        let mut changes = 0.0;
        for pair in series.get(..training).unwrap_or_default().windows(2) {
            if let [earlier, later] = pair {
                changes += (later - earlier).abs();
            }
        }
        let naive = changes / f64_from_usize(training.saturating_sub(1));
        let mase = mae / naive;
        Accuracy {
            mase: if naive == 0.0 || mase.is_nan() {
                0.0
            } else {
                mase
            },
            smape: relative / size,
            mae,
            rmse: (squares / size).sqrt(),
        }
    }
}

/// The points Excel holds out to score candidate weights: none up to 10
/// points, 40% up to 25 and a fifth, at least 10, after that.
const fn test_size(count: usize) -> usize {
    if count <= 10 {
        0
    } else if count <= 25 {
        count - (3 * count).div_ceil(5)
    } else {
        let fifth = count.div_ceil(5);
        if fifth > 10 {
            fifth
        } else {
            10
        }
    }
}

/// Runs the recursion over `series`, updating `state` and the seasonal
/// states, cycled from the first; returns the sum of squared one-step
/// errors.
fn smooth(series: &[f64], weights: Weights, state: &mut State, seasons: &mut [f64]) -> f64 {
    let mut squares = 0.0;
    let mut season = 0;
    for &value in series {
        let Some(seasonal) = seasons.get_mut(season) else {
            break;
        };
        let error = value - (state.level + state.trend + *seasonal);
        squares += error * error;
        state.level = state.level + state.trend + weights.level * error;
        state.trend += weights.trend * error;
        *seasonal += weights.season * error;
        season += 1;
        if season == seasons.len() {
            season = 0;
        }
    }
    squares
}

/// [`smooth`], keeping each point's one-step forecast in `forecasts`.
fn smooth_recording(
    series: &[f64],
    weights: Weights,
    state: &mut State,
    seasons: &mut [f64],
    forecasts: &mut Vec<f64>,
) {
    let mut season = 0;
    for &value in series {
        let Some(seasonal) = seasons.get_mut(season) else {
            break;
        };
        let forecast = state.level + state.trend + *seasonal;
        forecasts.push(forecast);
        let error = value - forecast;
        state.level = state.level + state.trend + weights.level * error;
        state.trend += weights.trend * error;
        *seasonal += weights.season * error;
        season += 1;
        if season == seasons.len() {
            season = 0;
        }
    }
}

/// Adds to `squares` the squared errors of the forecasts from `state` over
/// `test`, whose first point falls in season `first_season`.
fn holdout_squares(
    test: &[f64],
    state: State,
    seasons: &[f64],
    first_season: usize,
    squares: f64,
) -> f64 {
    let mut total = squares;
    let mut season = first_season;
    for (step, &value) in test.iter().enumerate() {
        let horizon = f64_from_usize(step + 1);
        let seasonal = seasons.get(season).copied().unwrap_or(0.0);
        let error = value - (state.level + horizon * state.trend + seasonal);
        total += error * error;
        season += 1;
        if season == seasons.len() {
            season = 0;
        }
    }
    total
}

/// The candidate whose one-step errors over the training points and
/// forecast errors over the holdout points have the least sum of squares;
/// the first of equal ones. The seasonal model sums the two parts apart.
fn choose_weights(
    extended: &[f64],
    start: &Start,
    candidates: &[Weights],
    seasonal: bool,
) -> Weights {
    let (training, test) = extended.split_at(extended.len() - test_size(extended.len()));
    let first_season = rem_floor(training.len(), start.seasons.len().max(1));
    let mut seasons = start.seasons.clone();
    let mut best: Option<(f64, Weights)> = None;
    for &candidate in candidates {
        seasons.copy_from_slice(&start.seasons);
        let mut state = start.state;
        let training_squares = smooth(training, candidate, &mut state, &mut seasons);
        let score = if seasonal {
            training_squares + holdout_squares(test, state, &seasons, first_season, 0.0)
        } else {
            holdout_squares(test, state, &seasons, first_season, training_squares)
        };
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, candidate));
        }
    }
    best.map_or(TREND_WEIGHTS[0], |(_, chosen)| chosen)
}

/// The least-squares slope of `values` against 1, 2, 3, …
fn slope(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let mut count = 0;
    let mut total = 0.0;
    for value in values.clone() {
        count += 1;
        total += value;
    }
    let size = f64_from_usize(count);
    let center = (size + 1.0) / 2.0;
    let mean = total / size;
    let mut products = 0.0;
    let mut squares = 0.0;
    for (index, value) in values.enumerate() {
        let offset = f64_from_usize(index + 1) - center;
        products += offset * (value - mean);
        squares += offset * offset;
    }
    products / squares
}

/// A series of fewer than 7 points continued to 7 along its least-squares
/// line, from its first point at odd positions and its second at even ones.
fn extend_trend(series: &[f64]) -> Vec<f64> {
    let mut extended = Vec::with_capacity(series.len().max(SHORTEST_TREND_SERIES));
    extended.extend_from_slice(series);
    if series.len() < SHORTEST_TREND_SERIES {
        let line = slope(series.iter().copied());
        for position in series.len()..SHORTEST_TREND_SERIES {
            let base = rem_floor(position, 2);
            let value = series.get(base).copied().unwrap_or(0.0);
            extended.push(value + f64_from_usize(position - base) * line);
        }
    }
    extended
}

/// The model without seasons starts on the least-squares line through its
/// first point.
fn trend_start(extended: &[f64]) -> Start {
    let trend = slope(extended.iter().copied());
    Start {
        state: State {
            level: extended.first().copied().unwrap_or(0.0) - trend,
            trend,
        },
        seasons: vec![0.0],
    }
}

/// A series continued to `3·period + ⌈period/2⌉` points: each new point
/// repeats its season's first point, moved by the mean of the seasons'
/// least-squares slopes.
fn extend_seasonal(series: &[f64], period: usize) -> Vec<f64> {
    let needed = 3 * period + period.div_ceil(2);
    let mut extended = Vec::with_capacity(series.len().max(needed));
    extended.extend_from_slice(series);
    if series.len() < needed {
        let drift = season_slope(series, period);
        for position in series.len()..needed {
            let base = rem_floor(position, period);
            let value = series.get(base).copied().unwrap_or(0.0);
            extended.push(value + f64_from_usize(position - base) * drift);
        }
    }
    extended
}

/// The mean, over the seasons with two points or more, of each season's
/// least-squares slope against its positions in the series.
fn season_slope(series: &[f64], period: usize) -> f64 {
    let mut total = 0.0;
    let mut seasons = 0;
    for season in 0..period {
        let points = series.iter().enumerate().skip(season).step_by(period);
        let mut count = 0;
        let mut positions = 0;
        let mut sum = 0.0;
        for (index, &value) in points.clone() {
            count += 1;
            positions += index + 1;
            sum += value;
        }
        if count < 2 {
            continue;
        }
        let size = f64_from_usize(count);
        let center = f64_from_usize(positions) / size;
        let mean = sum / size;
        let mut products = 0.0;
        let mut squares = 0.0;
        for (index, &value) in points {
            let offset = f64_from_usize(index + 1) - center;
            products += offset * (value - mean);
            squares += offset * offset;
        }
        total += products / squares;
        seasons += 1;
    }
    if seasons == 0 {
        0.0
    } else {
        total / f64_from_usize(seasons)
    }
}

/// The seasonal model's start: each season's mean, over a window of
/// `min(3·period, count - 2·period)` points from position `⌊period/2⌋`, of
/// its values less the running sum of the two-period slopes; then the
/// least-squares line of the deseasonalized series.
fn seasonal_start(extended: &[f64], period: usize) -> Start {
    let window_start = div_floor(period, 2).max(1);
    let gap = 2 * period;
    let window = (3 * period).min(extended.len().saturating_sub(gap));
    let gap_size = f64_from_usize(gap);
    let mut seasons = vec![0.0; period];
    let mut counts = vec![0_usize; period];
    let mut drift = 0.0;
    for step in 0..window {
        if step > 0 {
            let later = extended.get(step + gap - 1).copied().unwrap_or(0.0);
            let earlier = extended.get(step - 1).copied().unwrap_or(0.0);
            drift += (later - earlier) / gap_size;
        }
        let position = window_start + step - 1;
        let season = rem_floor(position, period);
        if let (Some(sum), Some(count)) = (seasons.get_mut(season), counts.get_mut(season)) {
            *sum += extended.get(position).copied().unwrap_or(0.0) - drift;
            *count += 1;
        }
    }
    let mut total = 0.0;
    for (sum, &count) in seasons.iter_mut().zip(&counts) {
        *sum /= f64_from_usize(count);
        total += *sum;
    }
    let mean = total / f64_from_usize(period);
    for season in &mut seasons {
        *season -= mean;
    }
    let deseasonalized = extended
        .iter()
        .zip(seasons.iter().cycle())
        .map(|(value, season)| value - season);
    let trend = slope(deseasonalized);
    let first = extended.first().copied().unwrap_or(0.0);
    let level = first - seasons.first().copied().unwrap_or(0.0) - trend;
    Start {
        state: State { level, trend },
        seasons,
    }
}

/// The sums `Σ_{j=1}^{steps-1} term(j)²` and `Σ_{j=1}^{steps} term(j)²` of
/// the variance for a whole `steps` ≥ 0, with
/// `term(j) = α + j·β + γ·[j is a whole period]`.
fn variance_sums(weights: Weights, period: usize, steps: f64) -> (f64, f64) {
    if steps == 0.0 {
        return (0.0, 0.0);
    }
    if steps > LONGEST_SUMMED_HORIZON {
        return (
            closed_variance_sum(weights, period, steps - 1.0),
            closed_variance_sum(weights, period, steps),
        );
    }
    let term_at = |index: f64, season: usize| {
        let seasonal = if period > 1 && season == period {
            weights.season
        } else {
            0.0
        };
        let term = weights.level + index * weights.trend + seasonal;
        term * term
    };
    let mut sum = 0.0;
    let mut season = 1;
    let mut index = 1.0;
    for _ in 1..excel_integer(steps).unwrap_or(0) {
        sum += term_at(index, season);
        index += 1.0;
        season = if season >= period { 1 } else { season + 1 };
    }
    (sum, sum + term_at(index, season))
}

/// `Σ_{j=1}^{last} term(j)²` in closed form, for a whole `last`.
fn closed_variance_sum(weights: Weights, period: usize, last: f64) -> f64 {
    let Weights {
        level,
        trend,
        season,
    } = weights;
    let first_powers = last * (last + 1.0) / 2.0;
    let second_powers = last * (last + 1.0) * (2.0 * last + 1.0) / 6.0;
    let mut sum =
        level * level * last + 2.0 * level * trend * first_powers + trend * trend * second_powers;
    if period > 1 {
        let length = f64_from_usize(period);
        let periods = (last / length).floor();
        let period_powers = length * periods * (periods + 1.0) / 2.0;
        sum += 2.0 * season * (level * periods + trend * period_powers) + season * season * periods;
    }
    sum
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

/// The standard normal quantile of `probability` in (0, 1), by AS 241.
fn normal_quantile(probability: f64) -> f64 {
    let offset = probability - 0.5;
    if offset.abs() <= CENTRAL_HALF_WIDTH {
        let input = CENTRAL_SHIFT - offset * offset;
        return polynomial(&CENTRAL_NUMERATOR, input) * offset
            / polynomial(&CENTRAL_DENOMINATOR, input);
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
    if offset < 0.0 {
        -quantile
    } else {
        quantile
    }
}
