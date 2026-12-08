//! Number conversions, the one home of `as` in the crate: the functions of
//! the engine's `convert.rs` that this crate calls, copied unchanged.
//!
//! An `as` cast can truncate, wrap, drop a sign or round without saying so,
//! and the history must never panic in release builds. Each function here
//! names what its conversion does with values that do not fit, so a caller
//! reads the rule at the call site and a reviewer checks it in one place.

// `usize_from_u32` is lossless only while `usize` holds every `u32`. Both are
// 32 bits on wasm32 and `usize` is wider on native targets.
const _: () = assert!(
    usize::BITS >= u32::BITS,
    "usize must hold every u32 for usize_from_u32 to be lossless"
);

/// Widens a `u32` row, column, id or offset to an index. Lossless.
#[inline(always)]
pub(crate) const fn usize_from_u32(value: u32) -> usize {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves usize holds every u32; From is not const"
    )]
    let index = value as usize;
    index
}

/// Narrows a length or index to `u32`. A sheet, a string pool and a formula
/// store all stay under `u32::MAX` entries, so a larger value is a bug: debug
/// builds stop on it, and release builds saturate rather than wrap to a small
/// index. Free on wasm32, where both types are 32 bits.
#[inline(always)]
pub(crate) fn u32_from_usize(value: usize) -> u32 {
    debug_assert!(
        u32::try_from(value).is_ok(),
        "u32_from_usize: {value} does not fit in u32"
    );
    u32::try_from(value).unwrap_or(u32::MAX)
}
