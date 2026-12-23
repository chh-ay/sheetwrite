---
"@sheetwrite/wasm": minor
---

**Breaking in `@sheetwrite/wasm`:** a `RangeSnapshot` moves to a new copy of the engine without a place in a sheet: use `RangeSnapshot.fromMemoryState(bytes)` in place of `store.importRangeMemoryState(bytes, sheet, row, col)`.
