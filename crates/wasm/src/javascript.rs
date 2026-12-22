//! What JavaScript gives the engine: the time, a random seed and bytes; and
//! what the engine's errors become there.

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_engine::{ChosenClock, Clock, TransferSource};

static JAVASCRIPT_CLOCK: Clock = Clock::new(js_sys::Date::now);

const MATH_RANDOM_BITS: u32 = 53;

pub(crate) fn chosen_clock() -> ChosenClock {
    ChosenClock::choose(&JAVASCRIPT_CLOCK)
        .unwrap_or_else(|_| wasm_bindgen::throw_str("the engine already reads another clock"))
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

/// The value of an engine call, or its error thrown to JavaScript.
pub(crate) fn or_throw<T>(result: Result<T, impl AsRef<str>>) -> T {
    result.unwrap_or_else(|error| wasm_bindgen::throw_str(error.as_ref()))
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
