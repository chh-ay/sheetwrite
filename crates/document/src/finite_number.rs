use std::cmp::Ordering;

use crate::record::decimal_number;

decimal_number!(
    /// A number that a file can hold, without a limit of its own.
    FiniteNumber,
    f64::MIN..=f64::MAX
);

impl FiniteNumber {
    pub(crate) const ZERO: Self = Self(0.0);
}

impl Ord for FiniteNumber {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl PartialOrd for FiniteNumber {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests;
