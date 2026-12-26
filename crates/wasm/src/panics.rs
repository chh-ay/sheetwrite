//! After a panic nothing in the engine can be trusted. The call that panicked
//! throws, but a later error can replace that one on its way out, so the engine
//! remembers it here.

use std::sync::OnceLock;

use wasm_bindgen::prelude::*;

static FIRST_PANIC: OnceLock<String> = OnceLock::new();

/// @enginePublic The module calls this itself when it starts.
#[wasm_bindgen(start)]
fn remember_panics() {
    std::panic::set_hook(Box::new(|panic| {
        _ = FIRST_PANIC.set(panic.to_string());
    }));
}

/// The message and the place of the panic that stopped this engine, or
/// `undefined` while it runs. It can always be called.
#[wasm_bindgen(js_name = firstPanic)]
#[must_use]
pub fn first_panic() -> Option<String> {
    FIRST_PANIC.get().cloned()
}
