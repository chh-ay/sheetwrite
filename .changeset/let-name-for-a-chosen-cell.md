---
"@sheetwrite/wasm": patch
---

A name in `LET` for a cell that `IF`, `IFS`, `SWITCH`, `CHOOSE` or `XLOOKUP` chooses stays that cell, as in Excel. So `=LET(x,IF(A1>1,A2,A3),MATCH(2,x,0))` finds its value, and `ISREF`, `ROW`, `COUNTBLANK` and `SUMIF` take such a name. They gave FALSE or an error before.
