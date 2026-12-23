//! The numbers equal to a criterion's number at the 15 digits that Excel compares.

use std::cell::Cell;
use std::cmp::Ordering;

use crate::cells::payload_num;

use super::number_format::significant_bounds;

/// The lowest and the highest number that equal one number.
#[derive(Clone, Copy, Debug)]
pub(super) struct NumberBand {
    pub(super) low: f64,
    pub(super) high: f64,
}

impl NumberBand {
    fn compare(self, number: f64) -> Ordering {
        if number < self.low {
            Ordering::Less
        } else if number > self.high {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// How far a number can be from one that equals it, as a share of it, rounded
/// up. Both round to the same 15 digits, and each is at most half a unit of the
/// last digit away from those: together one unit, at most 1e-14 of the number.
/// This is 1.4e-14, so rounding in [`EqualNumbers::is_almost`] can't miss one.
const ALMOST_EQUAL: f64 = 64.0 * f64::EPSILON;

/// Working the band out takes as long as reading about 200 cells. A longer
/// column takes it at once instead of looking for a cell that needs it.
const SHORT_COLUMN: usize = 200;

/// One number, and its band once a cell is so close that the band decides.
#[derive(Debug)]
pub(super) struct EqualNumbers {
    number: f64,
    band: Cell<Option<NumberBand>>,
}

impl EqualNumbers {
    pub(super) const fn of(number: f64) -> Self {
        Self {
            number,
            band: Cell::new(None),
        }
    }

    pub(super) fn compare(&self, other: f64) -> Ordering {
        self.band_among(&[other.to_bits()]).compare(other)
    }

    /// A band that decides each number of a column as the whole band does.
    /// Payloads of other kinds may be among them.
    pub(super) fn band_among(&self, payloads: &[u64]) -> NumberBand {
        let is_plain = payloads.len() <= SHORT_COLUMN
            && !payloads
                .iter()
                .any(|&payload| self.is_almost(payload_num(payload)));
        if is_plain {
            return NumberBand {
                low: self.number,
                high: self.number,
            };
        }

        let band = self.band.get().unwrap_or_else(|| whole_band(self.number));
        self.band.set(Some(band));
        band
    }

    /// Whether `other` is another number so close that it may be equal. The
    /// subtraction is exact for numbers that close.
    fn is_almost(&self, other: f64) -> bool {
        other != self.number && (other - self.number).abs() <= self.number.abs() * ALMOST_EQUAL
    }
}

fn whole_band(number: f64) -> NumberBand {
    let (near, far) = significant_bounds(number.abs());
    if number < 0.0 {
        NumberBand {
            low: -far,
            high: -near,
        }
    } else {
        NumberBand {
            low: near,
            high: far,
        }
    }
}

#[cfg(test)]
mod tests;
