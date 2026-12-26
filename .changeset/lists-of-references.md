---
"@sheetwrite/wasm": patch
---

`OFFSET`, `INDIRECT`, `TAKE`, `DROP` and `TRIMRANGE` of a range give one reference for each element when a position is an array, as in Excel. Before, only the first one counted: with 4, 6 and 4 in `A1:A3`, `=SUBTOTAL(9,OFFSET(A1,{0;1;2},0))` was 4 and is now 4, 6 and 4, and `=SUM(OFFSET(A1,{0;1},0))` was 4 and is now 10.

**Some formulas show an error or another number now, as Excel does.** `=OFFSET(A1,{0;1},0)` in a cell is `#VALUE!` twice, because an array can't show references, and `=COUNT(OFFSET(A1,{0;1},0,2,1))` is 0. To add up all cells of each reference, use `=SUM(SUBTOTAL(9,OFFSET(…)))`.
