---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

The engine now holds the heights, hidden rows, row groups and frozen rows and columns of a sheet. They move with their cells when rows or columns are inserted, removed or moved, and undo brings them back.

`CellStore.setRowVisibility` and `setFrozenLines` are gone. Change these settings with `changeObjects`, and tell the engine which rows a filter keeps with `setFilteredRows`. `rowSettings` and `frozenPanes` read the settings as JSON.
