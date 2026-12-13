//! The additive Holt-Winters model in error-correction form, as Excel's
//! FORECAST.ETS functions fit it. Excel does not publish its method; each
//! rule here was inferred from Excel's own results and verified bit for bit
//! against it (see the family's module documentation).
//!
//! With one-step error `e = y - ((level + trend) + season)`, each point moves
//! the level by `α·e + trend`, the trend by `β·e` and its season by `γ·e`.
//! A series without seasons is fitted as a model with two seasons that
//! start at 0 and move by `γ = ε`. Excel picks the weights from a fixed,
//! ordered candidate list, scoring each on a holdout split of the series.
//!
//! Every product and quotient is a separate double operation whose subnormal
//! result is flushed to zero, as Excel computes them.

use super::super::distributions::normal_inverse;
use crate::convert::{div_floor, excel_integer, f64_from_usize, rem_floor};
use crate::types::FormulaResult;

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

/// What FORECAST.ETS.STAT shows for γ when the model has no seasons, and
/// the weight its two hidden seasons move by: the spacing of doubles at 1.
pub(super) const NO_SEASON_WEIGHT: f64 = f64::EPSILON;

/// The weights Excel tries for a series without seasons, in its order (β
/// ascending, then α descending): a later candidate replaces the best only
/// with a strictly lower score.
const TREND_WEIGHTS: [Weights; 25] = [
    weights(0.9, 0.001, NO_SEASON_WEIGHT),
    weights(0.75, 0.001, NO_SEASON_WEIGHT),
    weights(0.5, 0.001, NO_SEASON_WEIGHT),
    weights(0.25, 0.001, NO_SEASON_WEIGHT),
    weights(0.126, 0.001, NO_SEASON_WEIGHT),
    weights(0.1, 0.001, NO_SEASON_WEIGHT),
    weights(0.002, 0.001, NO_SEASON_WEIGHT),
    weights(0.833_333, 0.083_333_3, NO_SEASON_WEIGHT),
    weights(0.166_667, 0.083_333_3, NO_SEASON_WEIGHT),
    weights(0.998, 0.099, NO_SEASON_WEIGHT),
    weights(0.1, 0.099, NO_SEASON_WEIGHT),
    weights(0.126, 0.125, NO_SEASON_WEIGHT),
    weights(0.666_667, 0.166_667, NO_SEASON_WEIGHT),
    weights(0.333_333, 0.166_667, NO_SEASON_WEIGHT),
    weights(0.998, 0.249, NO_SEASON_WEIGHT),
    weights(0.25, 0.249, NO_SEASON_WEIGHT),
    weights(0.5, 0.25, NO_SEASON_WEIGHT),
    weights(0.998, 0.499, NO_SEASON_WEIGHT),
    weights(0.5, 0.499, NO_SEASON_WEIGHT),
    weights(0.666_667, 0.5, NO_SEASON_WEIGHT),
    weights(0.998, 0.749, NO_SEASON_WEIGHT),
    weights(0.75, 0.749, NO_SEASON_WEIGHT),
    weights(0.833_333, 0.75, NO_SEASON_WEIGHT),
    weights(0.998, 0.899, NO_SEASON_WEIGHT),
    weights(0.9, 0.899, NO_SEASON_WEIGHT),
];

/// The weights Excel tries for a seasonal series, in its order (γ
/// ascending, then β ascending, then α descending).
const SEASONAL_WEIGHTS: [Weights; 39] = [
    weights(0.751, 0.001, 0.001),
    weights(0.501, 0.001, 0.001),
    weights(0.251, 0.001, 0.001),
    weights(0.126, 0.001, 0.001),
    weights(0.998, 0.099, 0.001),
    weights(0.126, 0.125, 0.001),
    weights(0.998, 0.249, 0.001),
    weights(0.5, 0.25, 0.001),
    weights(0.251, 0.25, 0.001),
    weights(0.998, 0.499, 0.001),
    weights(0.501, 0.5, 0.001),
    weights(0.998, 0.749, 0.001),
    weights(0.751, 0.75, 0.001),
    weights(0.998, 0.899, 0.001),
    weights(0.833_333, 0.083_333_3, 0.083_333_3),
    weights(0.166_667, 0.083_333_3, 0.083_333_3),
    weights(0.833_333, 0.75, 0.083_333_3),
    weights(0.9, 0.001, 0.099),
    weights(0.9, 0.899, 0.099),
    weights(0.002, 0.001, 0.125),
    weights(0.666_667, 0.166_667, 0.166_667),
    weights(0.333_333, 0.166_667, 0.166_667),
    weights(0.666_667, 0.5, 0.166_667),
    weights(0.75, 0.001, 0.249),
    weights(0.75, 0.749, 0.249),
    weights(0.251, 0.001, 0.25),
    weights(0.002, 0.001, 0.25),
    weights(0.5, 0.25, 0.25),
    weights(0.251, 0.25, 0.25),
    weights(0.5, 0.001, 0.499),
    weights(0.5, 0.499, 0.499),
    weights(0.002, 0.001, 0.5),
    weights(0.333_333, 0.166_667, 0.5),
    weights(0.25, 0.001, 0.749),
    weights(0.25, 0.249, 0.749),
    weights(0.002, 0.001, 0.75),
    weights(0.166_667, 0.083_333_3, 0.75),
    weights(0.1, 0.001, 0.899),
    weights(0.1, 0.099, 0.899),
];

/// The seasons of the model fitted to a series without seasons.
const NO_SEASON_PERIOD: usize = 2;

/// Excel multiplies each candidate's sum of squared errors by this.
const SCORE_SHARE: f64 = 0.1;

/// The β FORECAST.ETS.STAT shows, and CONFINT uses, after the drift fallback.
const FALLBACK_TREND_WEIGHT: f64 = 0.001;

/// Up to this many points, a series has no holdout, and its late trend is
/// every trend after the first point.
const SHORT_SERIES: usize = 10;

/// The holdout is at least this many points, and the share of the series
/// outside it at most [`TRAINING_SHARE`], at least [`TRAINING_FLOOR`].
const SHORTEST_HOLDOUT: usize = 10;
const TRAINING_SHARE: f64 = 0.8;
const TRAINING_FLOOR: f64 = 0.4;

/// The seasonal start reads at most this many seasons of the series.
const START_SEASONS: usize = 5;

/// Each season's padding slope comes from its first points, at most this many.
const SLOPE_POINTS: usize = 4;

/// A forecast below this in magnitude, at least [`TINY_DECADES`] decades
/// below the starting trend, is shown as 0.
const TINY_FORECAST: f64 = 3e-7;
const TINY_DECADES: f64 = 3.0;

/// The product `left·right`, with a subnormal result flushed to zero.
fn product(left: f64, right: f64) -> f64 {
    let result = left * right;
    if result.abs() < f64::MIN_POSITIVE {
        0.0
    } else {
        result
    }
}

/// The quotient `numerator / denominator`, with a subnormal result flushed
/// to zero.
fn quotient(numerator: f64, denominator: f64) -> f64 {
    let result = numerator / denominator;
    if result.abs() < f64::MIN_POSITIVE {
        0.0
    } else {
        result
    }
}

/// The level, trend and seasons while the recursion runs; `seasons[phase]`
/// belongs to the points whose position is `phase` modulo the period.
#[derive(Clone, Debug)]
struct State {
    level: f64,
    trend: f64,
    seasons: Vec<f64>,
}

impl State {
    /// One error-correction step at `value` in season `phase`; returns the
    /// one-step forecast.
    fn update(&mut self, value: f64, phase: usize, weights: Weights) -> f64 {
        let Some(season) = self.seasons.get_mut(phase) else {
            return f64::NAN;
        };
        let forecast = (self.level + self.trend) + *season;
        let error = value - forecast;
        self.level += product(weights.level, error) + self.trend;
        self.trend += product(weights.trend, error);
        *season += product(weights.season, error);
        forecast
    }

    /// Moves the seasons' mean into the level, adding the seasons from the
    /// one updated last back, after `steps` points.
    fn center_seasons(&mut self, steps: usize) {
        let period = self.seasons.len();
        let latest = steps + period - 1;
        let mut sum = 0.0;
        for back in 0..period {
            sum += self
                .seasons
                .get(rem_floor(latest - back, period))
                .copied()
                .unwrap_or(0.0);
        }
        let mean = quotient(sum, f64_from_usize(period));
        for season in &mut self.seasons {
            *season -= mean;
        }
        self.level += mean;
    }
}

/// A fitted model: its weights and its state after the last point.
#[derive(Debug)]
pub(super) struct Fit {
    weights: Weights,
    /// The β shown and used for intervals: the chosen one, or
    /// [`FALLBACK_TREND_WEIGHT`] after the drift fallback.
    shown_trend: f64,
    seasonal: bool,
    /// The seasons of the model: the season length, or 2 without seasons.
    period: usize,
    /// The trend the recursion started from.
    start_trend: f64,
    state: State,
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
    pub(super) fn new(series: &[f64], requested_period: usize) -> Self {
        let seasonal = requested_period >= 2
            && requested_period.saturating_add(1).saturating_mul(10)
                <= series.len().saturating_mul(7);
        let period = if seasonal {
            requested_period
        } else {
            NO_SEASON_PERIOD
        };
        let padded = padded(series, period, seasonal);
        let start = if seasonal {
            seasonal_start(&padded, period)
        } else {
            trend_start(&padded)
        };
        let candidates: &[Weights] = if seasonal {
            &SEASONAL_WEIGHTS
        } else {
            &TREND_WEIGHTS
        };
        let weights = choose_weights(&padded, &start, period, candidates);
        let mut state = start.clone();
        let mut forecasts = Vec::with_capacity(series.len());
        let mut trends = Vec::with_capacity(series.len());
        for (index, &value) in series.iter().enumerate() {
            forecasts.push(state.update(value, rem_floor(index, period), weights));
            trends.push(state.trend);
        }
        let unsteady = late_trend_is_unsteady(&trends);
        if unsteady {
            let last = series.last().copied().unwrap_or(0.0);
            let last_season = state
                .seasons
                .get(rem_floor(series.len().saturating_sub(1), period))
                .copied()
                .unwrap_or(0.0);
            state.level = last - last_season;
            state.trend = start.trend;
        }
        let shown_trend = if unsteady {
            FALLBACK_TREND_WEIGHT
        } else {
            weights.trend
        };
        state.center_seasons(series.len());
        Self {
            weights,
            shown_trend,
            seasonal,
            period,
            start_trend: start.trend,
            state,
            forecasts,
        }
    }

    /// The weights as FORECAST.ETS.STAT shows them.
    pub(super) const fn shown_weights(&self) -> Weights {
        Weights {
            level: self.weights.level,
            trend: self.shown_trend,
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
        below + product(fraction, self.whole_forecast(whole + 1.0) - below)
    }

    fn whole_forecast(&self, horizon: f64) -> f64 {
        let steps = excel_integer(horizon).unwrap_or(0);
        let count = i64::try_from(self.forecasts.len()).unwrap_or(i64::MAX);
        let period = i64::try_from(self.period).unwrap_or(1).max(1);
        let phase = count
            .saturating_add(steps)
            .saturating_sub(1)
            .rem_euclid(period);
        let season = usize::try_from(phase)
            .ok()
            .and_then(|index| self.state.seasons.get(index))
            .copied()
            .unwrap_or(0.0);
        let result = (self.state.level + product(horizon, self.state.trend)) + season;
        let magnitude = result.abs();
        let start = self.start_trend.abs();
        let tiny = magnitude > 0.0
            && magnitude < TINY_FORECAST
            && magnitude < start
            && (start / magnitude).log10().abs() >= TINY_DECADES;
        if tiny {
            0.0
        } else {
            result
        }
    }

    /// The half-width of the prediction interval at `horizon` (positive)
    /// for confidence `level` in [0, 1): `z·√variance`, with `z` the
    /// standard normal quantile of `(1 + level)/2`.
    pub(super) fn interval(&self, series: &[f64], horizon: f64, level: f64) -> FormulaResult<f64> {
        if level == 0.0 {
            return Ok(0.0);
        }
        let mut squares = 0.0;
        for (value, forecast) in series.iter().zip(&self.forecasts) {
            let error = value - forecast;
            squares += product(error, error);
        }
        let mean_square = quotient(squares, f64_from_usize(series.len()));
        let whole = horizon.trunc();
        let fraction = horizon - whole;
        let below = if whole >= 1.0 {
            self.variance(whole, mean_square)
        } else {
            0.0
        };
        let variance = if fraction == 0.0 {
            below
        } else {
            below + product(fraction, self.variance(whole + 1.0, mean_square) - below)
        };
        Ok(product(
            normal_inverse((1.0 + level) / 2.0)?,
            variance.sqrt(),
        ))
    }

    /// The forecast variance at a whole `horizon` ≥ 1, in Excel's closed
    /// form of `σ²·(1 + Σ_{j<h} (α + j·β + γ·[j is a whole period])²)`.
    fn variance(&self, horizon: f64, mean_square: f64) -> f64 {
        if horizon == 1.0 {
            return mean_square;
        }
        let Weights {
            level: alpha,
            season: gamma,
            ..
        } = self.weights;
        let beta = self.shown_trend;
        let period = f64_from_usize(self.period);
        let squares = quotient(
            product(product(product(horizon, 2.0 * horizon - 1.0), beta), beta),
            6.0,
        );
        let trend_part = product(
            (product(product(horizon, alpha), beta) + squares) + product(alpha, alpha),
            horizon - 1.0,
        );
        let base = 1.0 + trend_part;
        let periods = quotient(horizon - 1.0, period).floor();
        let season_term = product(product(periods + 1.0, period), beta) + gamma;
        let season_part = product(product(2.0 * alpha + season_term, gamma), periods);
        product(season_part + base, mean_square)
    }

    /// MASE, SMAPE, MAE and RMSE of the one-step forecasts over the holdout
    /// points, or over every point of a short series.
    pub(super) fn accuracy(&self, series: &[f64]) -> Accuracy {
        let count = series.len();
        let holdout = holdout_size(count, self.period);
        let training = count - holdout;
        let window = if holdout > 0 { training } else { 0 };
        let mut absolute = 0.0;
        let mut squares = 0.0;
        let mut relative = 0.0;
        for (value, forecast) in series.iter().zip(&self.forecasts).skip(window) {
            let error = value - forecast;
            absolute += error.abs();
            squares += product(error, error);
            let scale = value.abs() + forecast.abs();
            if scale > 0.0 {
                relative += quotient(product(2.0, error.abs()), scale);
            }
        }
        let size = f64_from_usize(count - window);
        let mae = quotient(absolute, size);
        let mut changes = 0.0;
        for pair in series.get(..training).unwrap_or_default().windows(2) {
            if let [earlier, later] = pair {
                changes += (later - earlier).abs();
            }
        }
        let naive = quotient(changes, f64_from_usize(training.saturating_sub(1)));
        Accuracy {
            mase: if naive == 0.0 || naive.is_nan() {
                0.0
            } else {
                quotient(mae, naive)
            },
            smape: quotient(relative, size),
            mae,
            rmse: quotient(squares, size).sqrt(),
        }
    }
}

/// The points held out to score candidate weights in a series of `count`
/// points with `period` seasons: none up to 10 points; otherwise a fifth
/// (rounded up), at least two periods and 10 points, at most `⌊0.4·count⌋`.
fn holdout_size(count: usize, period: usize) -> usize {
    if count <= SHORT_SERIES {
        return 0;
    }
    let length = f64_from_usize(count);
    let training = excel_integer((TRAINING_SHARE * length).floor()).unwrap_or(0);
    let mut holdout = count
        .saturating_sub(usize::try_from(training).unwrap_or(0))
        .max(2 * period);
    if holdout <= SHORTEST_HOLDOUT {
        holdout = SHORTEST_HOLDOUT;
    }
    let longest =
        usize::try_from(excel_integer((TRAINING_FLOOR * length).floor()).unwrap_or(0)).unwrap_or(0);
    holdout.min(longest)
}

/// Whether the trends after the middle of the series (after the first point
/// for a short one) vary more than their mean: Excel then forecasts from the
/// last point along the starting trend.
fn late_trend_is_unsteady(trends: &[f64]) -> bool {
    let count = trends.len();
    let (late, divisor) = if count > SHORT_SERIES {
        let half = div_floor(count, 2);
        (trends.get(half + 1..).unwrap_or_default(), half)
    } else {
        (trends.get(1..).unwrap_or_default(), count)
    };
    let mut sum = 0.0;
    let mut squares = 0.0;
    for &trend in late {
        sum += trend;
        squares += product(trend, trend);
    }
    let size = f64_from_usize(divisor);
    let mean = quotient(sum, size);
    if mean == 0.0 {
        return true;
    }
    let deviation = if divisor <= 1 {
        0.0
    } else {
        let degrees = size - 1.0;
        quotient(squares - quotient(product(sum, sum), degrees), degrees)
            .abs()
            .sqrt()
    };
    quotient(deviation, mean).abs() > 1.0
}

/// The least-squares slope of `values` against 1, 2, 3, …, as Excel
/// computes it: `(n·Σxy - Σx·Σy) / (n·Σx² - (Σx)²)` with Σx and Σx² from
/// their closed forms, rounded.
pub(super) fn slope(values: &[f64]) -> f64 {
    let count = f64_from_usize(values.len());
    if values.len() == 1 {
        return 0.0;
    }
    let positions = (count * (count + 1.0) / 2.0).round();
    let squares = ((count / 3.0) * (count + 1.0) * (count + 0.5)).round();
    let mut sum = 0.0;
    let mut products = 0.0;
    let mut position = 0.0;
    for &value in values {
        position += 1.0;
        sum += value;
        products += product(position, value);
    }
    quotient(
        product(count, products) - product(positions, sum),
        product(count, squares) - product(positions, positions),
    )
}

/// The series continued to about `3.5·period` points when it is shorter:
/// each new point repeats the point a whole number of periods before it,
/// moved along a slope (each season's slope over its first points for a
/// seasonal series, the least-squares slope otherwise).
fn padded(series: &[f64], period: usize, seasonal: bool) -> Vec<f64> {
    let count = series.len();
    let mut padded = series.to_vec();
    if 7 * period < 2 * count {
        return padded;
    }
    let mut extension = div_floor(7 * period - 2 * count + 1, 2);
    let slope_per_step = if period > count {
        let last = series.last().copied().unwrap_or(0.0);
        padded.resize(period, last);
        extension = extension.saturating_sub(period - count);
        0.0
    } else if seasonal {
        let mut total = 0.0;
        for phase in 0..period {
            let firsts: Vec<f64> = series
                .iter()
                .skip(phase)
                .step_by(period)
                .take(SLOPE_POINTS)
                .copied()
                .collect();
            total += slope(&firsts);
        }
        let size = f64_from_usize(period);
        quotient(quotient(total, size), size)
    } else {
        slope(series)
    };
    let base = padded.len();
    for offset in 0..extension {
        let anchor = rem_floor(base + offset, period);
        let value = padded.get(anchor).copied().unwrap_or(0.0);
        padded.push(value + product(f64_from_usize(base + offset - anchor), slope_per_step));
    }
    padded
}

/// The model without seasons starts on the least-squares line through its
/// first point, with both hidden seasons at 0.
fn trend_start(padded: &[f64]) -> State {
    let trend = slope(padded);
    State {
        level: padded.first().copied().unwrap_or(0.0) - trend,
        trend,
        seasons: vec![0.0; NO_SEASON_PERIOD],
    }
}

/// The seasonal model's start, from at most five seasons: each season is
/// the mean of its points less the moving average of the two periods after
/// them, the seasons are centered, and the trend is the least-squares slope
/// of the series less its seasons.
fn seasonal_start(padded: &[f64], period: usize) -> State {
    let used = padded
        .get(..padded.len().min(START_SEASONS * period))
        .unwrap_or_default();
    let window = 2 * period;
    let window_size = f64_from_usize(window);
    let mut running = 0.0;
    for value in used.iter().take(window) {
        running += value;
    }
    let mut averages = Vec::with_capacity(used.len().saturating_sub(window));
    for end in window..used.len() {
        averages.push(quotient(running, window_size));
        running -= used.get(end - window).copied().unwrap_or(0.0);
        running += used.get(end).copied().unwrap_or(0.0);
    }
    let offset = div_floor(period, 2).saturating_sub(1);
    let half = period - div_floor(period, 2);
    // Slot `period + 1 - phase` of Excel's state vector holds the season of
    // `phase`; slot `half + 2 - p` (wrapping by the period) gets raw season p.
    let mut slots = vec![0.0; period];
    for raw_phase in 0..period {
        let mut sum = 0.0;
        let mut count = 0.0;
        for (start, average) in averages.iter().enumerate().skip(raw_phase).step_by(period) {
            sum += used.get(start + offset).copied().unwrap_or(0.0);
            sum -= average;
            count += 1.0;
        }
        let slot = if raw_phase <= half {
            half + 2 - raw_phase
        } else {
            half + 2 + period - raw_phase
        };
        if let Some(entry) = slots.get_mut(period + 1 - slot) {
            *entry = quotient(sum, count);
        }
    }
    let mut level = padded.first().copied().unwrap_or(0.0) - slots.first().copied().unwrap_or(0.0);
    let mut sum = 0.0;
    for season in slots.iter().rev() {
        sum += season;
    }
    let mean = quotient(sum, f64_from_usize(period));
    level += mean;
    for season in &mut slots {
        *season -= mean;
    }
    let deseasonalized: Vec<f64> = padded
        .iter()
        .zip(slots.iter().cycle())
        .map(|(value, season)| value - season)
        .collect();
    let trend = slope(&deseasonalized);
    State {
        level: level - trend,
        trend,
        seasons: slots,
    }
}

/// The candidate with the least score, the first of equal ones; a score of 0
/// ends the search. A candidate's score is 0.1 times its sum of squared
/// one-step errors, with the state updated over the training points and only
/// moved along its trend over the holdout; a candidate stops as soon as its
/// sum passes the best score.
fn choose_weights(padded: &[f64], start: &State, period: usize, candidates: &[Weights]) -> Weights {
    let training = padded.len() - holdout_size(padded.len(), period);
    let mut state = start.clone();
    let mut best: Option<(f64, Weights)> = None;
    for &candidate in candidates {
        state.clone_from(start);
        let limit = best.map_or(f64::INFINITY, |(score, _)| score / SCORE_SHARE);
        let mut squares = 0.0;
        let mut passed = false;
        for (index, &value) in padded.iter().enumerate() {
            let phase = rem_floor(index, period);
            let error = if index < training {
                value - state.update(value, phase, candidate)
            } else {
                let season = state.seasons.get(phase).copied().unwrap_or(0.0);
                let error = value - ((state.level + state.trend) + season);
                state.level += state.trend;
                error
            };
            squares += product(error, error);
            if squares > limit {
                passed = true;
                break;
            }
        }
        if passed {
            continue;
        }
        let score = product(squares, SCORE_SHARE);
        if best.is_none_or(|(chosen, _)| score < chosen) {
            best = Some((score, candidate));
            if score == 0.0 {
                break;
            }
        }
    }
    best.map_or(candidates[0], |(_, chosen)| chosen)
}
