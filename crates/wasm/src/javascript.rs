//! What JavaScript gives the engine: the time, a random seed and bytes; and
//! what the engine's errors become there.

use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_engine::host::ChosenClock;
use sheetwrite_engine::host::Clock;
use sheetwrite_engine::TransferSource;
use wasm_bindgen::JsError;

const MILLISECONDS_PER_MINUTE: f64 = 60_000.0;

static JAVASCRIPT_CLOCK: Clock = Clock::new(local_milliseconds);

/// Time and offset come from one `Date`: read apart, they could lie on either
/// side of a change to daylight saving time.
fn local_milliseconds() -> f64 {
    let now = js_sys::Date::new_0();

    now.get_time() - now.get_timezone_offset() * MILLISECONDS_PER_MINUTE
}

const MATH_RANDOM_BITS: u32 = 53;

pub(crate) fn chosen_clock() -> Result<ChosenClock, JsError> {
    Ok(ChosenClock::choose(&JAVASCRIPT_CLOCK)?)
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "`Math.random` is a multiple of 2^-53 below 1, so the product is a whole number below 2^53"
)]
pub(crate) fn random_seed() -> u64 {
    (js_sys::Math::random() * (1u64 << MATH_RANDOM_BITS) as f64) as u64
}

/// An engine error for an export to return. wasm-bindgen throws it once the
/// store is free again; a throw from inside Rust would leave it borrowed.
pub(crate) fn javascript_error(error: impl AsRef<str>) -> JsError {
    JsError::new(error.as_ref())
}

pub(crate) struct JavaScriptBytes(pub(crate) js_sys::Uint8Array);

impl TransferSource for JavaScriptBytes {
    fn byte_length(&self) -> usize {
        usize_from_u32(self.0.length())
    }

    fn copy_chunk(&self, offset: usize, chunk: &mut [u8]) {
        let start = u32_from_usize(offset);
        let end = u32_from_usize(offset + chunk.len());

        self.0.subarray(start, end).copy_to(chunk);
    }
}
