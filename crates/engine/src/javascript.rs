//! What the engine takes from JavaScript. Elsewhere only the exports know it,
//! through `wasm_bindgen` and the errors they throw.

#[cfg(feature = "host-functions")]
mod host_functions;

use wasm_bindgen::prelude::*;

use crate::clock::{ChosenClock, Clock};
use crate::sheet_handle::SheetHandle;
use crate::store::range_transfer::RangeSnapshot;
use crate::store::CellStore;
use crate::transfer::TransferSource;

static JAVASCRIPT_CLOCK: Clock = Clock::new(js_sys::Date::now);

const MATH_RANDOM_BITS: u32 = 53;

fn chosen_clock() -> ChosenClock {
    ChosenClock::choose(&JAVASCRIPT_CLOCK)
        .unwrap_or_else(|_| wasm_bindgen::throw_str("the engine already reads another clock"))
}

struct JavaScriptBytes(js_sys::Uint8Array);

impl TransferSource for JavaScriptBytes {
    fn byte_length(&self) -> usize {
        self.0.length() as usize
    }

    fn copy_chunk(&self, offset: usize, chunk: &mut [u8]) {
        let end = offset + chunk.len();
        self.0.subarray(offset as u32, end as u32).copy_to(chunk);
    }
}

#[wasm_bindgen]
impl CellStore {
    /// An empty workbook with no sheets.
    #[wasm_bindgen(constructor)]
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "`Default` would let Rust code make a store without choosing its clock and seed"
    )]
    pub fn new() -> Self {
        let seed = (js_sys::Math::random() * (1u64 << MATH_RANDOM_BITS) as f64) as u64;
        Self::for_host(chosen_clock(), seed)
    }

    /// Import into a fresh instance; failure never mutates the source store.
    #[wasm_bindgen(js_name = importMemoryState)]
    #[must_use]
    pub fn import_memory_state(bytes: js_sys::Uint8Array) -> Self {
        Self::read_memory_state(chosen_clock(), &JavaScriptBytes(bytes))
            .unwrap_or_else(|error| wasm_bindgen::throw_str(&error))
    }

    /// Rebuilds a range snapshot from the bytes `exportMemoryState` wrote, for
    /// the range that starts at row `row_start`, column `col_start` of `sheet`.
    /// Throws when the bytes are not a valid range transfer.
    #[wasm_bindgen(js_name = importRangeMemoryState)]
    pub fn import_range_memory_state(
        &self,
        bytes: js_sys::Uint8Array,
        sheet: u32,
        row_start: u32,
        col_start: u32,
    ) -> RangeSnapshot {
        let handle = SheetHandle::from_raw(sheet);
        self.read_range_memory(&JavaScriptBytes(bytes), handle, row_start, col_start)
            .unwrap_or_else(|error| wasm_bindgen::throw_str(&error))
    }
}
