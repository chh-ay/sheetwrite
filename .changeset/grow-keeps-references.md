---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/queries": patch
---

Growing a sheet at its end no longer changes formulas. `=SUM(A1:A100)` on a sheet of 30 rows became `=SUM(A1:A110)` when a paste, a pivot table, a query or `insertRows(30, 10)` added 10 rows below the last one; it now stays as written, and undo takes the rows off again without changing it. The operations `addRows`, `removeRows`, `addColumns` and `removeColumns` have a new option `atEnd: true` for this. Without it, references follow as before.
