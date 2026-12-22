---
"@sheetwrite/wasm": patch
---

One error no longer spoils a whole array, as in Excel:

- `SORT`, `SORTBY`, `GROUPBY` and `PIVOTBY` sort errors after the other values, and empty cells last in both directions. Before, one error made the whole result that error, and empty cells sorted as 0.
- `MAP`, `BYROW`, `BYCOL`, `MAKEARRAY` and `SCAN` keep an error in its own cell: `MAP({1,0,2},LAMBDA(x,1/x))` is `1, #DIV/0!, 0.5`.
- `MAP` over arrays of different sizes is `#N/A` where one of them has no value.
- `SORT` takes a list of columns and a list of orders, as in `SORT(A1:C9,{1,2},{1,-1})`.
