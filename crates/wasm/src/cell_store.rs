use std::mem::ManuallyDrop;

use sheetwrite_engine::FindSession;
use wasm_bindgen::prelude::*;

/// The workbook-wide store: every sheet, one string pool.
#[wasm_bindgen]
#[derive(Debug)]
pub struct CellStore(
    pub(crate) ManuallyDrop<sheetwrite_engine::CellStore>,
    /// Its find bar's session.
    pub(crate) FindSession,
);

impl CellStore {
    pub(crate) fn of(store: sheetwrite_engine::CellStore) -> Self {
        Self(ManuallyDrop::new(store), FindSession::default())
    }
}

/// The engine frees the store. Freeing it here would compile all the code for
/// that a second time, 15 KB of the first download.
impl Drop for CellStore {
    #[expect(
        unsafe_code,
        reason = "`ManuallyDrop` gives its value back only this way"
    )]
    fn drop(&mut self) {
        // SAFETY: `drop` runs once, and nothing uses the store after it.
        let store = unsafe { ManuallyDrop::take(&mut self.0) };

        store.free();
    }
}
