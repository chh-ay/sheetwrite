---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
---

The engines are built with Rust 1.100.1 and wasm-bindgen 0.2.130 (was 1.99.0 and 0.2.125). No API change. The generated bindings now free the memory of earlier arguments when a later argument of the same call fails to convert, and return strings and arrays from the engine without an extra copy.
