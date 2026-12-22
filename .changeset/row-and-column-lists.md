---
"@sheetwrite/wasm": patch
---

`ROW` and `COLUMN` of a range give the number of every row or column, as in Excel, instead of only the first. `=ROW(A1:A6)` spills 1 to 6, `=SUMPRODUCT(ROW(A1:A5))` is 15 where it was 1, and `=SUM(SMALL(A1:A6,ROW(A1:A3)))` adds the three smallest values. The reference can also come from a name, a table column, `INDEX`, `OFFSET`, `INDIRECT`, `IF`, `CHOOSE`, `LET` or `TAKE`: `=ROW(INDEX(A1:A6,3))` is 3 and no longer `#VALUE!`. Formulas from XLSX files that Excel did not save as dynamic arrays keep their one result.
