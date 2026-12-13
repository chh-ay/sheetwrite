---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

Host functions can be async, as Excel's custom functions can. A function that returns a promise shows `#BUSY!` until it settles, then its result, and the formulas that read it recalculate. Formulas that call it with the same arguments share one call and its result. With `cancelable: true` the function receives a call object first, whose `signal` aborts once no cell waits for the result: the cell was edited, cleared or recalculated with other arguments, or the grid was destroyed. A rejected promise shows `#VALUE!`. `whenFormulasCalculated(store)` from `@sheetwrite/core/functions` resolves once every call has settled. An XLSX export writes a `#BUSY!` formula without a saved result.

A host function can return an error, such as `{ kind: "error", error: "#N/A" }`, which the formula shows; it showed `#VALUE!`.

`getCellLoadState` reports a cell of a dense datasource sheet as `"unloaded"` while the grid shows it loading, as on a paged sheet; it reported `"loaded-empty"`.
