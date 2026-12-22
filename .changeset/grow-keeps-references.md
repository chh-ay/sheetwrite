---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/queries": patch
---

Growing a sheet at its end no longer changes formulas. `=SUM(A1:A100)` on a sheet of 30 rows became `=SUM(A1:A110)` when a paste, a pivot table, a query or `insertRows(30, 10)` added 10 rows below the last one; it now stays as written, also after undo and after restoring an older version.

The operations `addRows`, `removeRows`, `addColumns` and `removeColumns` have a new option `atEnd: true` for this. Without it, references follow as before. With it:

- An operation that isn't at the sheet's end is refused.
- Rows or columns that hold data aren't taken away. So undoing "add rows" is refused, with the address of the cell, while someone else's data is in the last rows. Before, that data was deleted.

`@sheetwrite/wasm` has `resizeRows` and `resizeColumns`.
