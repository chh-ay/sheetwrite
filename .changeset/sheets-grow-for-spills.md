---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

A sheet now grows for an array result that is longer or wider than the sheet, as in Excel, where every sheet has 1,048,576 rows. Before, `=SEQUENCE(100)` on a sheet of 50 rows showed `#SPILL!` although nothing was in its way. The rows are added with the edit in the grid, and one undo takes both back. Data grids and sheets that a datasource fills don't grow.

**Several people:**

- When two people's edits need more rows at the same time, the sheet gets enough for both, and nobody has to reload. This holds for spills, pastes and pivot tables. Rows that people add on purpose are still added for each of them.
- Rows that a pivot table added to its sheet now reach the others. Before, only the person who changed the pivot had them.
- Undoing a paste past the end of the sheet, or rows that were added and filled in one step, now works after someone else has written in the added rows or added more below: their rows and values stay, and the rest is undone. Before, the whole undo was refused.

`addRows`, `removeRows`, `addColumns` and `removeColumns` have a new option `automatic: true`, together with `atEnd`, for rows and columns that an edit needs. A server that applies operations itself has to know it: `addRows` then means that the sheet has at least `at + count` rows, and `addColumns` the same for columns, where missing ones before `at` are blank and get the keys `col_<index>`. `@sheetwrite/wasm` has `sheetsWithoutRoom`.
