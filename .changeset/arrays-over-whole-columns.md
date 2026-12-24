---
"@sheetwrite/wasm": patch
---

Array formulas over whole columns and long ranges give Excel's results, and long arrays are calculated faster:

- `ROW` and `COLUMN` of a range give every row or column. `=SUM(ROW(A1:A10))` is 55, where it was 1, and `=MAX(IF(A:A<>"",ROW(A:A)))` finds the last filled row, where it gave 1.
- A calculated range keeps the size that you write, also past the sheet's last row. `=COUNT(A1:A2000*1)` on a sheet of 1,000 rows is 2,000, where it was 1,000.
- `UNIQUE`, `SORT`, `FILTER`, `VLOOKUP` with a list of values and other array functions take whole columns on a sheet with Excel's full 1,048,576 rows. They gave `#NUM!` there, and `=SUM(IFERROR(VLOOKUP(A:A,A:B,2,FALSE),0))` showed 0 without an error.
- A calculated row can be wider than a sheet: `=SUM(TOROW(A:A))` works, and `=TOROW(A:A)` shows `#SPILL!` as in Excel.
- Arithmetic and comparisons over 1,000 cells or more, as in `=SUM((A1:A1000=5)*B1:B1000)`, take about 40% less time, and `FILTER` about 30% less.

**Upgrading:** `=ROW(A1:A3)` in a cell now fills three cells, as in Excel, and shows `#SPILL!` when one of them isn't free. Write `=ROW()` or `=ROW(A1)` for one row number.
