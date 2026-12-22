---
"@sheetwrite/wasm": patch
---

Array functions take an argument whose size only the calculation tells. `=SORT(IF(D1>0,A1:A4,0))`, `=UNIQUE(SEQUENCE(D1))`, `=MAP(IF(D1>0,A1:A4,0),LAMBDA(v,v*2))` and `=SORT(TRIMRANGE(A1:B8))` give the array instead of `#VALUE!`. This also covers `FILTER`, `TRANSPOSE`, `TAKE`, `DROP`, `SCAN`, `BYROW`, `BYCOL`, `HSTACK`, `VSTACK`, `SORTBY`, `MMULT`, `MINVERSE`, `FREQUENCY`, `LINEST` and `TREND`.

`TAKE`, `DROP` and `INDEX` keep every row or column when that argument is left empty, so `=TAKE(A1:B4,,1)` gives the first column, and `=SUM(INDEX(A1:B4,,2))` adds up the second. `DROP` with a count of 0 keeps everything instead of giving `#CALC!`, `TAKE` and `DROP` take counts of any size, and `=SEQUENCE(0)` is `#CALC!` instead of `#VALUE!`, as in Excel.

An array that is too large is refused before anything is calculated when the formula tells its size. 400 cells with `=SUM(HSTACK(SEQUENCE(600000),SEQUENCE(600000)))` took several seconds and now take about a millisecond.
