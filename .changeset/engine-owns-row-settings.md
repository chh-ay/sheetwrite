---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

The engine now holds the heights, hidden rows, row groups and frozen rows and columns of a sheet. They move with their cells when rows or columns are inserted, removed or moved, and undo brings them back.

It holds no more than an XLSX file can. So a row can be 546 pixels high at most, and a higher one gets that height, both in a saved document and when it is set. A saved document with more than seven row groups inside each other opens without the innermost ones. Two groups of one level that touch are one group, as in Excel.

`CellStore.setRowVisibility` and `setFrozenLines` are gone. Change these settings with `changeObjects`, and tell the engine which rows a filter keeps with `setFilteredRows`. `rowSettings` and `frozenPanes` read the settings as JSON.
