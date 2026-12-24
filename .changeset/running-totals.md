---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

Running totals calculate much faster. `=SUM(A$1:A5)` filled down a column no longer adds all rows above again in every row, and the same holds for `COUNT`, `COUNTA`, `AVERAGE`, `MIN` and `MAX`. An edit takes time with the number of rows below it, not with its square. The results are the same to the last digit.
