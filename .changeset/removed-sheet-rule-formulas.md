---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Removing a sheet turns the references to it in the formulas of other sheets' conditional formats and data validation rules into `#REF!`, as Excel does: `=Data!$A$1>5` becomes `=#REF!>5`, and the rest of the formula stays as written. Before, the formula kept naming the removed sheet. Undoing the removal restores the formulas.

New engine function `removeFormulaSheet(source, sheet)` returns formula text with its references to a sheet replaced by `#REF!`.
