---
"@sheetwrite/wasm": patch
"@sheetwrite/queries": patch
---

Internal: the Rust crates deny lossless casts written with `as`, struct literals out of field order, casts to the type a value already has, lifetimes named for one use, and unexplained enum size differences. No behaviour change.
