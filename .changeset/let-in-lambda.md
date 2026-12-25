---
"@sheetwrite/wasm": patch
---

A `LET` that gives a range or an array a name and ends in one value works inside `MAP`, `BYROW`, `BYCOL`, `SCAN`, `REDUCE` and `MAKEARRAY`, as an argument of `VSTACK`, and behind a defined name: `=MAP(A1:A3,LAMBDA(a,LET(prices,B1:B9,SUM(prices)*a)))`. Before, it gave `#VALUE!`. The same goes for a name of an empty cell that the `LET` doesn't use.

`REDUCE` goes on after a step that fails with an error, also when the step works with arrays, so a later step can recover with `IFERROR`.
