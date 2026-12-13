//! Number conversions, the one home of `as` in the crate. Each function names
//! what its conversion does with values that do not fit, as the engine's
//! `convert.rs` does; this crate keeps only the ones it calls.

/// Widens a `u64` to the `f64` that Power Query M numbers are. Exact up to
/// 2^53; a larger value rounds to the nearest `f64`, as M itself stores it.
#[inline(always)]
pub(crate) const fn f64_from_u64(value: u64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "M numbers are doubles, so a value above 2^53 rounds as M rounds it"
    )]
    let number = value as f64;
    number
}
