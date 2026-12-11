//! The season length FORECAST.ETS.SEASONALITY reports, and FORECAST.ETS
//! uses when its seasonality is 1. Inferred from Excel's results:
//!
//! 1. The series less its least-squares line, standardized, gives the period
//!    of its strongest frequency: the peak of its periodogram on a grid of
//!    half steps (the series padded to twice its length), refined between
//!    the grid points by a parabola through the logarithms of the powers.
//! 2. Of the two whole lags around that period, the one with the higher
//!    autocorrelation is the candidate (each lag's products averaged over its
//!    `count - lag` pairs).
//! 3. The candidate counts when it lies within `count / 2.5`, is a local
//!    maximum of the autocorrelation, and its autocorrelation is above 0.1.
//!
//! This agrees with Excel on every recorded case, on 97% of pure sinusoids
//! and on about 69% of random series; the family's documentation names the
//! gap.

use super::model::slope;
use crate::convert::{div_floor, excel_integer, f64_from_usize};
use core::f64::consts::PI;

/// The correlation a candidate needs to count as a season.
const SEASON_CORRELATION: f64 = 0.1;

/// A season repeats at least `REPEATS_PARTS / REPEATS_WHOLE` = 2.5 times.
const REPEATS_WHOLE: usize = 5;
const REPEATS_PARTS: usize = 2;

/// Longer series are analysed on their last points only.
const LONGEST_ANALYSED: usize = 2048;

/// The shortest series with a season.
const SHORTEST_SERIES: usize = 4;

/// The detected season length of `full_series`, or 0.
pub(super) fn seasonality(full_series: &[f64]) -> usize {
    let series = full_series
        .get(full_series.len().saturating_sub(LONGEST_ANALYSED)..)
        .unwrap_or_default();
    let count = series.len();
    let longest = div_floor(REPEATS_PARTS * count, REPEATS_WHOLE);
    if count < SHORTEST_SERIES || longest < 2 {
        return 0;
    }
    let deviations = detrended_deviations(series);
    let squares = deviations
        .iter()
        .map(|deviation| deviation * deviation)
        .fold(0.0, |sum, square| sum + square);
    if squares == 0.0 {
        return 0;
    }
    let period = strongest_period(&deviations, squares);
    let variance = squares / f64_from_usize(count);
    let correlation = |lag: usize| {
        if lag >= count {
            return 0.0;
        }
        let mut products = 0.0;
        for (earlier, later) in deviations.iter().zip(&deviations[lag..]) {
            products += earlier * later;
        }
        products / f64_from_usize(count - lag) / variance
    };
    let below = excel_integer(period.floor())
        .ok()
        .and_then(|lag| usize::try_from(lag).ok())
        .unwrap_or(0);
    let above = below + 1;
    let candidate = if below < 2 || correlation(above) > correlation(below) {
        above
    } else {
        below
    };
    if candidate < 2 || candidate > longest {
        return 0;
    }
    let value = correlation(candidate);
    let is_peak = value > correlation(candidate - 1) && value >= correlation(candidate + 1);
    if is_peak && value > SEASON_CORRELATION {
        candidate
    } else {
        0
    }
}

/// The period of the strongest frequency of `deviations` (with sum of
/// squares `squares`), from its periodogram at frequencies `j / (2·count)`.
fn strongest_period(deviations: &[f64], squares: f64) -> f64 {
    let count = deviations.len();
    let deviation = (squares / f64_from_usize(count - 1)).sqrt();
    let powers: Vec<f64> = (0..=count)
        .map(|step| {
            let angle = PI * f64_from_usize(step) / f64_from_usize(count);
            let mut real = 0.0;
            let mut imaginary = 0.0;
            for (position, value) in deviations.iter().enumerate() {
                let phase = angle * f64_from_usize(position);
                let scaled = value / deviation;
                real += scaled * phase.cos();
                imaginary -= scaled * phase.sin();
            }
            real * real + imaginary * imaginary
        })
        .collect();
    let mut strongest = 1;
    for step in 2..=count {
        if powers[step] > powers[strongest] {
            strongest = step;
        }
    }
    let before = powers[strongest - 1];
    let after = powers.get(strongest + 1).copied().unwrap_or(0.0);
    let shift = if before > 0.0 && after > 0.0 {
        let (low, middle, high) = (before.ln(), powers[strongest].ln(), after.ln());
        let curvature = low - 2.0 * middle + high;
        if curvature == 0.0 {
            0.0
        } else {
            0.5 * (low - high) / curvature
        }
    } else {
        0.0
    };
    2.0 * f64_from_usize(count) / (f64_from_usize(strongest) + shift)
}

/// The residuals of `series` from its least-squares line, less their mean.
fn detrended_deviations(series: &[f64]) -> Vec<f64> {
    let size = f64_from_usize(series.len());
    let mean = series.iter().fold(0.0, |sum, value| sum + value) / size;
    let trend = slope(series);
    let intercept = mean - trend * (size + 1.0) / 2.0;
    let mut residuals: Vec<f64> = series
        .iter()
        .enumerate()
        .map(|(index, value)| value - (intercept + trend * f64_from_usize(index + 1)))
        .collect();
    let residual_mean = residuals.iter().fold(0.0, |sum, residual| sum + residual) / size;
    for residual in &mut residuals {
        *residual -= residual_mean;
    }
    residuals
}
