---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Find no longer misses very large and very small numbers, such as 1E+300 and 1E-300, in a column without a number format. It lost them a moment after the find bar opened.
