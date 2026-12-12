//! Number conversions, each named after its rule, so no other module needs `as`.

const _: () = assert!(
    usize::BITS >= u32::BITS,
    "a usize holds every u32 on the targets this crate builds for"
);

/// The largest whole number below which every whole `f64` is exact: 2^53.
const EXACT_INTEGER_END: f64 = 9_007_199_254_740_992.0;

/// Widens a 32-bit count or index; lossless on every supported target.
#[must_use]
pub(crate) fn usize_from_u32(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Narrows a length to the 32 bits a ZIP field or an index holds, saturating.
#[must_use]
pub(crate) fn u32_from_usize(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Widens a length to a file offset; lossless on every supported target.
#[must_use]
pub(crate) fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Narrows a file offset or size to an in-memory length, saturating.
#[must_use]
pub(crate) fn usize_from_u64(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The whole number `value` holds, when it is one in `0..2^53`.
#[must_use]
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range check above the cast proves it exact; std has no checked f64-to-u64"
)]
pub(crate) fn whole_from_f64(value: f64) -> Option<u64> {
    let exact = (0.0..EXACT_INTEGER_END).contains(&value) && value.fract() == 0.0;
    exact.then_some(value as u64)
}

/// The `f64` of a whole number of at most 15 decimal digits, which is exact.
#[must_use]
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "callers pass at most 15 digits, below 2^53; std has no From<u64> for f64"
)]
pub(crate) fn f64_from_digits(value: u64) -> f64 {
    debug_assert!(value < 1_000_000_000_000_000, "more than 15 decimal digits");
    value as f64
}
