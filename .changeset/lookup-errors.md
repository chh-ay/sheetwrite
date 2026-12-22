---
"@sheetwrite/wasm": patch
---

Find a match below an error. `MATCH`, `XMATCH`, `VLOOKUP`, `HLOOKUP`, `LOOKUP` and `XLOOKUP` returned the first error they met in the list instead of passing over it, and matched an empty cell when looking for `0`, `FALSE` or `""`. Both now work as in Excel, and so do approximate and binary searches of lists that hold mixed types or aren't sorted.
