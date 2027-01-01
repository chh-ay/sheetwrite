---
"@sheetwrite/xlsx": patch
"@sheetwrite/wasm": patch
---

XLSX export marks more formulas as always calculated, as Excel does: also those that read only the filled cells of an array with changing results, such as `=A2*2` below `=RANDARRAY(3)` in `A1`.
