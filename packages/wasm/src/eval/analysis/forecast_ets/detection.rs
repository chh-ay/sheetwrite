//! The season length FORECAST.ETS.SEASONALITY reports, and FORECAST.ETS
//! uses when its seasonality is 1: the first local maximum of the
//! autocorrelation of the series less its least-squares line, at lags 2 to
//! `⌊0.4·count⌋`, when that correlation is above 0.1; otherwise 0, no
//! seasons. Inferred from Excel's results; it reproduces every recorded
//! case, and about 70% of random series (see the family's documentation).

use crate::convert::{div_floor, f64_from_usize};

/// The correlation a local maximum needs to count as a season.
const SEASON_CORRELATION: f64 = 0.1;

/// The longest lag tried, as a fraction `LONGEST_LAG_SHARE / 5` of the
/// count: 0.4.
const LONGEST_LAG_SHARE: usize = 2;
const LONGEST_LAG_PARTS: usize = 5;

/// The detected season length of `series`, or 0.
pub(super) fn seasonality(series: &[f64]) -> usize {
    let count = series.len();
    let longest = div_floor(LONGEST_LAG_SHARE * count, LONGEST_LAG_PARTS);
    if longest < 2 {
        return 0;
    }
    let deviations = detrended_deviations(series);
    let spread: f64 = deviations
        .iter()
        .map(|deviation| deviation * deviation)
        .fold(0.0, |sum, square| sum + square);
    let correlation = |lag: usize| {
        if spread == 0.0 || lag >= count {
            return 0.0;
        }
        let mut products = 0.0;
        for (earlier, later) in deviations.iter().zip(&deviations[lag..]) {
            products += earlier * later;
        }
        products / spread
    };
    let mut previous = correlation(1);
    let mut current = correlation(2);
    for lag in 2..=longest {
        let next = correlation(lag + 1);
        if current > previous && current >= next {
            return if current > SEASON_CORRELATION { lag } else { 0 };
        }
        previous = current;
        current = next;
    }
    0
}

/// The residuals of `series` from its least-squares line, less their mean.
fn detrended_deviations(series: &[f64]) -> Vec<f64> {
    let count = series.len();
    let size = f64_from_usize(count);
    let center = (size + 1.0) / 2.0;
    let mean = series.iter().fold(0.0, |sum, value| sum + value) / size;
    let mut products = 0.0;
    let mut squares = 0.0;
    for (index, value) in series.iter().enumerate() {
        let offset = f64_from_usize(index + 1) - center;
        products += offset * (value - mean);
        squares += offset * offset;
    }
    let slope = products / squares;
    let intercept = mean - slope * (size + 1.0) / 2.0;
    let mut residuals: Vec<f64> = series
        .iter()
        .enumerate()
        .map(|(index, value)| value - (intercept + slope * f64_from_usize(index + 1)))
        .collect();
    let residual_mean = residuals.iter().fold(0.0, |sum, residual| sum + residual) / size;
    for residual in &mut residuals {
        *residual -= residual_mean;
    }
    residuals
}
