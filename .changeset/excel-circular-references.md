---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Circular references work as in Excel while iterative calculation is off:

- A formula that reads its own cell, directly or through other formulas, shows 0 instead of `#CYCLE!`, and so does every formula that reads it, also one entered later: with `A1` = `=A1+1`, `=LEN(A1)` shows 0. An edit that breaks the loop calculates them again. `#CYCLE!` is gone from the error values, and `REF_CYCLE` from `@sheetwrite/core`.
- An XLSX file keeps the values Excel saved for a loop and the formulas that read it, as Excel shows them when it opens the file, until an edit reaches the loop. Turning iteration off also keeps the values a loop shows. The new `saved` field of a snapshot cell holds a formula's saved value.
- `store.circularReferences()` lists each loop's cells. The grid's `circular-reference` event reports an edit that closes a new loop, and `grid.getCircularReference()` returns the cell the spreadsheet shell's status bar names, as in "Circular References: A1". The first edit that closes a loop opens a warning, once, as in Excel.
- A pivot table whose output keeps changing its own source keeps its last output instead of showing `#CYCLE!`.
