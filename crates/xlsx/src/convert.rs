//! Number conversions, each named after its rule, so no other module needs `as`.

const _: () = assert!(
    usize::BITS >= u32::BITS,
    "a usize holds every u32 on the targets this crate builds for"
);

/// Widens a 32-bit size or offset; lossless on every supported target.
#[must_use]
pub(crate) fn usize_from_u32(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Widens a length to a file offset; lossless on every supported target.
#[must_use]
pub(crate) fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Narrows a size in a file to a length in memory, saturating.
#[must_use]
pub(crate) fn usize_from_u64(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
