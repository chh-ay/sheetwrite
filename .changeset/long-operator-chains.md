---
"@sheetwrite/wasm": patch
---

Formulas can hold as many operators in a row as Excel allows. `=1+1+1+…` with 4,096 terms used to stop the engine, so the workbook could not be used any more, and more than 256 terms gave `#NUM!`. The same goes for `&`, `*`, `/`, `^`, signs (`---1`) and percent signs (`1%%%`). Two comparisons in a row (`=1=1=1`) and a repeated `@` are accepted, as in Excel.
