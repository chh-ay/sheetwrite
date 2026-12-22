---
"@sheetwrite/wasm": patch
---

Clearing, pasting over or undoing a range reads only the formulas in it, not every formula on the sheet. For one cell of a sheet with 100,000 formulas, that is 100 times faster.
