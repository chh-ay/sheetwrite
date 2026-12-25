---
"@sheetwrite/wasm": patch
---

Whole columns in `LET`, `LAMBDA` and `BYCOL` calculate in time with their data. `=LET(r,A:A*1,SUM(r)+MAX(r))` over 1,000 rows takes less than a millisecond instead of 30, and 3 MB instead of 44. `=LET(r,A:A*1,TAKE(SORT(r),2))` and `=BYCOL(A:B,LAMBDA(c,ROWS(UNIQUE(c))))` give their result instead of `#NUM!`. `BYROW` and `BYCOL` over a few rows take about a fifth less time.
