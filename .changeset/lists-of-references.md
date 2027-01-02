---
"@sheetwrite/wasm": patch
---

`OFFSET`, `INDIRECT`, `TAKE`, `DROP` and `TRIMRANGE` of a range give one reference for each element when a position is an array, as in Excel. Before, only the first one counted: with 4, 6 and 4 in `A1:A3`, `=SUBTOTAL(9,OFFSET(A1,{0;1;2},0))` was 4 and is now 4, 6 and 4, and `=SUM(OFFSET(A1,{0;1},0))` was 4 and is now 10.

**Some formulas show an error or another number now, as Excel does.** `=OFFSET(A1,{0;1},0)` in a cell is `#VALUE!` twice, because an array can't show references, and `=COUNT(OFFSET(A1,{0;1},0,2,1))` is 0. To add up all cells of each reference, use `=SUM(SUBTOTAL(9,OFFSET(…)))`.

**In XLSX files without Excel's mark for array formulas,** `HSTACK`, `SORTBY`, `DROP`, `TOCOL`, `GROUPBY` and seven more take a calculation such as `A1:A3*1` whole, as Excel does. Before, they read one cell of it: `=SUM(HSTACK(A1:A3*1,B1:B3))` gave another sum without an error.

`CHISQ.TEST`, `T.TEST`, `XIRR` and `XNPV` compare the sizes of their two lists before an error inside one of them decides: `=CHISQ.TEST({#VALUE!;1},{1;2;3})` is `#N/A`, as in Excel.
