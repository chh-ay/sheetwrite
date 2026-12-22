//! The sums over two lists paired by position, which PEARSON, CORREL, the
//! covariances and the straight-line fit share. The order of the additions
//! decides the last digits of a result, so all of them take the sums from here.

use crate::types::{FormulaError, FormulaResult, Value};

/// One cell of a paired list, as the sums read it.
#[expect(
    variant_size_differences,
    reason = "a 16-byte `Copy` value per paired cell; boxing the number would allocate per cell"
)]
#[derive(Clone, Copy)]
pub(super) enum PairedCell {
    Number(f64),
    Error(FormulaError),
    /// Text, a logical value or a blank: the pair is left out.
    Skipped,
}

impl PairedCell {
    pub(super) const fn of(value: &Value) -> Self {
        match value {
            Value::Number(number) => Self::Number(*number),
            Value::Error(error) => Self::Error(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => Self::Skipped,
        }
    }
}

/// The first pass over the pairs: how many there are, and both totals.
#[derive(Default)]
pub(super) struct PairTotals {
    count: f64,
    sum_x: f64,
    sum_y: f64,
}

impl PairTotals {
    #[inline]
    pub(super) fn add(&mut self, x_value: f64, y_value: f64) {
        self.count += 1.0;
        self.sum_x += x_value;
        self.sum_y += y_value;
    }

    /// Whether both totals are finite, and with them every number added.
    pub(super) const fn are_finite(&self) -> bool {
        self.sum_x.is_finite() && self.sum_y.is_finite()
    }

    /// Both means, from which the second pass adds the deviations.
    pub(super) fn means(&self) -> FormulaResult<PairedSums> {
        if self.count < 1.0 {
            return Err(FormulaError::DivZero);
        }

        Ok(PairedSums {
            count: self.count,
            mean_x: self.sum_x / self.count,
            mean_y: self.sum_y / self.count,
            sxx: 0.0,
            syy: 0.0,
            sxy: 0.0,
        })
    }
}

/// The means of the pairs, and the products of the deviations from them.
pub(super) struct PairedSums {
    pub(super) count: f64,
    pub(super) mean_x: f64,
    pub(super) mean_y: f64,
    pub(super) sxx: f64,
    pub(super) syy: f64,
    pub(super) sxy: f64,
}

impl PairedSums {
    /// The sums of two lists. Lists of different sizes are `#N/A`; after that
    /// the first error decides, pair by pair, that of `ys` before that of `xs`.
    pub(super) fn of(
        ys: impl ExactSizeIterator<Item = PairedCell> + Clone,
        xs: impl ExactSizeIterator<Item = PairedCell> + Clone,
    ) -> FormulaResult<Self> {
        if ys.len() != xs.len() {
            return Err(FormulaError::Na);
        }

        let mut totals = PairTotals::default();
        for pair in ys.clone().zip(xs.clone()) {
            match pair {
                (PairedCell::Error(error), _) | (_, PairedCell::Error(error)) => return Err(error),
                (PairedCell::Number(y_value), PairedCell::Number(x_value)) => {
                    totals.add(x_value, y_value);
                }
                _ => {}
            }
        }

        let mut sums = totals.means()?;
        for pair in ys.zip(xs) {
            if let (PairedCell::Number(y_value), PairedCell::Number(x_value)) = pair {
                sums.add(x_value, y_value);
            }
        }

        Ok(sums)
    }

    #[inline]
    pub(super) fn add(&mut self, x_value: f64, y_value: f64) {
        let dx = x_value - self.mean_x;
        let dy = y_value - self.mean_y;
        self.sxx += dx * dx;
        self.syy += dy * dy;
        self.sxy += dx * dy;
    }

    /// The correlation as PEARSON and CORREL give it.
    pub(super) fn correlation(&self) -> FormulaResult<f64> {
        self.correlation_over(self.count)
    }

    /// The covariance over both standard deviations, each sum divided by
    /// `size`. Rounding can take it just past 1, as in Excel.
    pub(super) fn correlation_over(&self, size: f64) -> FormulaResult<f64> {
        let deviation_x = (divisor(self.sxx)? / size).sqrt();
        let deviation_y = (divisor(self.syy)? / size).sqrt();

        Ok(self.sxy / size / (deviation_x * deviation_y))
    }
}

/// A sum of squares to divide by. Excel gives `#NUM!` for one too large for a
/// number, and takes one below the smallest normal number for zero.
pub(super) const fn divisor(sum: f64) -> FormulaResult<f64> {
    if !sum.is_finite() {
        Err(FormulaError::Num)
    } else if sum.is_normal() {
        Ok(sum)
    } else {
        Err(FormulaError::DivZero)
    }
}

/// Excel looks at a list of one value before it compares the sizes: an empty
/// one is `#VALUE!`, and an error is the result.
pub(super) const fn check_lone_value(value: &Value) -> FormulaResult<()> {
    match value {
        Value::Blank => Err(FormulaError::Value),
        Value::Error(error) => Err(*error),
        Value::Number(_) | Value::Text(_) | Value::Bool(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
