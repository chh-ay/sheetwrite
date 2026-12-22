---
"@sheetwrite/wasm": minor
---

`GROUPBY` and `PIVOTBY` take several functions, with Excel's headers, labels and totals. `=GROUPBY(A1:A12,E1:E12,HSTACK(SUM,AVERAGE))` gives a column for each function and `VSTACK(SUM,MAX)` a row for each. A second row or column holds their labels, as in `VSTACK(HSTACK(SUM,MAX),{"Total","Largest"})`. LAMBDAs work in the list, and so does any formula that gives one, such as `CHOOSE({1,2},SUM,MAX)`, a defined name or a `LET` name.

One function can now be any function that works on a list of values, such as `MODE.SNGL` or `ROWS`. A function or LAMBDA that returns an array gives `#VALUE!` in each group instead of failing the whole formula.

`PIVOTBY` with one function and several value columns leaves the total column empty, as Excel does.

The filter of both functions can leave out the header row: `=GROUPBY(A1:A12,E1:E12,SUM,3,0,,B2:B12="Desk")`. For data without headers, one true value keeps every row. A filter that keeps no row gives `#VALUE!` instead of `#CALC!`.
