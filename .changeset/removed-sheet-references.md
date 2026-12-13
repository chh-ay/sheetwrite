---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

A cell that refers to a cell of another sheet (a `ref` value) is cleared when that sheet is removed, keeping its style, as it already is when the target's row or column is deleted. It used to stay behind showing `#REF!` with no target, and while it did, editing a range that held it threw "history snapshot contains an unknown reference target" and `releaseEngineMemory()` failed with "invalid transferred formula". Undoing the removal brings the reference back as before.
