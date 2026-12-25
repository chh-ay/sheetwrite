---
"@sheetwrite/wasm": patch
---

A `LET` that gives a range or an array a name and ends in one value works inside `MAP`, `BYROW`, `BYCOL`, `SCAN`, `REDUCE` and `MAKEARRAY`, and as an argument of `VSTACK`: `=MAP(A1:A3,LAMBDA(a,LET(prices,B1:B9,SUM(prices)*a)))`. Before, it gave `#VALUE!`. The same goes for a name of an empty cell that the `LET` doesn't use.
