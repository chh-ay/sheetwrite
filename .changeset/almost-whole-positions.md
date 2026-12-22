---
"@sheetwrite/wasm": patch
---

`INDEX`, `VLOOKUP`, `HLOOKUP` and `SEQUENCE` take a calculated position or size that is a hair below a whole number as that number, as Excel does: `=INDEX(A1:A6,3-0.0000001)` is the third row, where it was the second. `=INDEX(A1:B6,3,-0.000000001)` counts as column 0 again and no longer gives `#VALUE!`.
