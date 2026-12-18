//! Number conversions, each named after its rule, so no other module needs `as`.

const _: () = assert!(
    usize::BITS >= u32::BITS,
    "a usize holds every u32 on the targets this crate builds for"
);

/// Widens a 32-bit offset to a length; lossless on every supported target.
#[must_use]
pub(crate) fn usize_from_u32(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Narrows a length to the 32 bits an index or an offset JavaScript reads holds, saturating.
#[must_use]
pub(crate) fn u32_from_usize(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
