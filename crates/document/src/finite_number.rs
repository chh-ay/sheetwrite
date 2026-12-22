use crate::record::decimal_number;

decimal_number!(
    /// A number that a file can hold, without a limit of its own.
    FiniteNumber,
    f64::MIN..=f64::MAX
);

impl FiniteNumber {
    pub(crate) const ZERO: Self = Self(0.0);
}

#[cfg(test)]
mod tests;
