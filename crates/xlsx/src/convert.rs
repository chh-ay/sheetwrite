//! Number conversions, each named after its rule, so no other module needs `as`.

#[must_use]
pub(crate) fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Narrows a size in a file to a length in memory, saturating.
#[must_use]
pub(crate) fn usize_from_u64(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
