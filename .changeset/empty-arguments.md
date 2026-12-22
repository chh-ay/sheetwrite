---
"@sheetwrite/wasm": patch
---

An argument left empty counts as an empty value, as in Excel: 0, empty text or FALSE. `=ROUND(2.567,)` is 3 instead of `#VALUE!`, `=AVERAGE(5,)` is 2.5 instead of 5, and `=COUNT(5,)` is 2 instead of 1. Functions from the Analysis ToolPak, such as `EDATE`, give `#N/A` when a required argument is empty. Where Excel refuses an empty argument when a formula is entered, such as `=COUNTIF(,4)`, the grid does too and says why.

An empty cell or a TRUE that `IF`, `CHOOSE`, `INDEX`, `XLOOKUP`, `LET` or `LAMBDA` passes on is still read as a cell: `=SUM(IF(TRUE,B1))` skips TRUE in B1, as `=SUM(B1)` does.
