---
"@sheetwrite/wasm": patch
---

An error from the function in `GROUPBY` or `PIVOTBY` stays in its own group. `=GROUPBY(A1:A9,B1:B9,LAMBDA(v,FILTER(v,v>99)))` was a single `#CALC!`; now each group without a match shows it and the others show their value. A function that returns an array, such as `LAMBDA(v,TAKE(v,1))`, gives `#VALUE!` in its groups, as in Excel.

`=EXPAND(A1:B3,D9)` with an empty D9 is `#VALUE!`, as in Excel, because an empty cell is a size of 0. Only a size left out keeps the array's own.

`=COUNT(XLOOKUP(2,A1:A3,D1:D3&""))` counts the found text when it's a number, as in Excel. It gave 0.
