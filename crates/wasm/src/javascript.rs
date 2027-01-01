//! What JavaScript gives the engine: the time, random numbers and bytes; and
//! what the engine's errors become there.

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_document::Opening;
use sheetwrite_engine::{ChosenClock, Clock, TransferSource};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues, catch)]
    fn fill_with_random(bytes: &mut [u8]) -> Result<(), JsValue>;
}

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

/// `Math.random` has too few bits for a number that must never come twice.
pub(crate) fn new_opening() -> Result<Opening, JsError> {
    let mut bytes = [0; size_of::<u64>()];
    fill_with_random(&mut bytes).map_err(|_| {
        JsError::new("Sheetwrite: a workbook needs crypto.getRandomValues, which is missing here")
    })?;
    Ok(Opening::new(u64::from_le_bytes(bytes)))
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
