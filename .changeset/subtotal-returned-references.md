---
"@sheetwrite/wasm": patch
---

`SUBTOTAL` and `AGGREGATE` leave out hidden rows and nested subtotals when their range comes from another function, as Excel does: `=SUBTOTAL(109,INDEX(A1:B9,0,1))`, `IF`, `CHOOSE`, `TAKE`, `DROP`, `XLOOKUP`, `OFFSET`, `INDIRECT`, `LET`, a `LAMBDA` parameter or a union. Before, some of these counted hidden rows without an error and others were `#VALUE!`. `ISREF`, `AREAS`, `CELL` and the range operator recognize the same references, and `MAP`, `BYROW`, `BYCOL`, `SCAN` and `REDUCE` pass each cell or row as a reference.
