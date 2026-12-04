---
"@sheetwrite/wasm": minor
"@sheetwrite/formulas": minor
---

The engine can hold a typed error constant, such as `#N/A`, as a cell's value, as Excel does: `CellStore.setError` writes one by its error slot, and packed block writes take the new error kind with the slot as the entry's number. A typed error is an error value to every reader: `ISERROR`, `ISNA` and `ERROR.TYPE` see it, `SUM` and `SUMPRODUCT` return it, criteria such as `COUNTIF(range, "#N/A")` match it, sorts and filters treat it as an error, and windows show its code. It is no formula. The cell kind values change: an error is kind 4, and a formula moves from 4 to 8.
