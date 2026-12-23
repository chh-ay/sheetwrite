//! The numbers equal to a criterion's number at the 15 digits that Excel compares.

use std::cell::Cell;
use std::cmp::Ordering;

use crate::calc::CmpOp;
use crate::cells::payload_num;

use super::number_format::significant_bounds;

/// The lowest and the highest number that equal one number.
#[derive(Clone, Copy, Debug)]
pub(super) struct NumberBand {
    pub(super) low: f64,
    pub(super) high: f64,
}

/// The numbers that an operator asks for are one of these parts, or all others.
#[derive(Clone, Copy)]
pub(super) enum BandPart {
    Within,
    /// The band and everything above it.
    FromLow,
    Above,
}

impl BandPart {
    /// The part for `op`, and whether `op` asks for it and not for the others.
    pub(super) const fn of(op: CmpOp) -> (Self, bool) {
        match op {
            CmpOp::Eq => (Self::Within, true),
            CmpOp::Ne => (Self::Within, false),
            CmpOp::Ge => (Self::FromLow, true),
            CmpOp::Lt => (Self::FromLow, false),
            CmpOp::Gt => (Self::Above, true),
            CmpOp::Le => (Self::Above, false),
        }
    }
}

/// Finite numbers of one sign whose bits follow each other.
#[derive(Clone, Copy)]
pub(super) struct NumberBits {
    first: u64,
    last_offset: u64,
}

impl NumberBits {
    const fn between(first: u64, last: u64) -> Self {
        Self {
            first,
            last_offset: last - first,
        }
    }

    /// Whether the number with these bits is one of them, in one comparison. An
    /// infinity isn't.
    #[inline]
    pub(super) const fn contains(self, bits: u64) -> bool {
        bits.wrapping_sub(self.first) <= self.last_offset
    }
}

impl NumberBand {
    /// The numbers that `part` names. `None` when their bits don't follow each
    /// other: they have both signs, or 0 is one of them, which has two forms.
    pub(super) fn bits(self, part: BandPart) -> Option<NumberBits> {
        let [low, high] = [self.low.to_bits(), self.high.to_bits()];
        let most = f64::MAX.to_bits();
        match part {
            // The bits of negative numbers go down as the numbers go up.
            BandPart::Within if self.low > 0.0 || self.high < 0.0 => {
                Some(NumberBits::between(low.min(high), low.max(high)))
            }
            BandPart::FromLow if self.low > 0.0 => Some(NumberBits::between(low, most)),
            BandPart::Above if self.high > 0.0 && self.high < f64::MAX => {
                Some(NumberBits::between(high + 1, most))
            }
            BandPart::Within | BandPart::FromLow | BandPart::Above => None,
        }
    }

    pub(super) fn contains(self, number: f64) -> bool {
        number >= self.low && number <= self.high
    }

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
        if let Some(band) = self.band.get() {
            return band;
        }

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

        let band = whole_band(self.number);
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
