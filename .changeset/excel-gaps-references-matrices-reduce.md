---
"@sheetwrite/wasm": patch
---

More formulas give Excel's results:

- `ISREF` is TRUE for a call that returns a reference, such as `ISREF(INDEX(A1:B3,2,2))`, `ISREF(XLOOKUP(…))` or `ISREF(A1:LET(r,B3,r))`.
- `CELL` and `FORMULATEXT` read the cell that `INDEX`, `XLOOKUP`, `TAKE` or `LET` returns, so `CELL("address",INDEX(A1:B3,2,2))` is `$B$2`.
- `MMULT`, `MINVERSE` and `MDETERM` work on matrices up to 1,024 × 1,024. Before this change they stopped near 126 × 126.
- `REDUCE` keeps an array accumulator, and that array can change size from one element to the next, so `REDUCE(0,SEQUENCE(5),LAMBDA(a,b,VSTACK(a,b)))` has 6 rows. An error from one step is passed to the next step as a value, as in Excel.
