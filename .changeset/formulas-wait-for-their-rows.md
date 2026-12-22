---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

On a sheet with `datasourceStorage: { mode: "paged" }`, a formula that reads rows still loading shows `#GETTING_DATA` until they arrive, also when it handles errors. With half of `A1:A10` loaded, `=IFERROR(SUM(A1:A10),0)` showed 0, and `=IF(ISERROR(A8),"missing","ok")` showed "missing" for a row that was on its way. `ISBLANK`, `ISNUMBER`, `TYPE` and `CELL` wait in the same way. In dense storage, formulas still calculate with the rows that are there.
