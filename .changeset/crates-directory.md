---
---

The Rust crates move to `crates/engine`, `crates/history` and `crates/queries`; every built WebAssembly module and every published file is the same, apart from the build scripts of `@sheetwrite/wasm` and `@sheetwrite/queries`, which point at the new paths.
