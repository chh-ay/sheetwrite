---
"@sheetwrite/wasm": minor
---

`CellStore` has four new calls that change a workbook as a whole: `edit`, `check`, `undo` and `redo`. They take and return JSON.

- **`edit`** makes all the edits of a list, or none of them when one is refused. The answer says which cells were written or moved, and names each problem.
- **`check`** gives the same answer and changes nothing.
- **`undo` and `redo`** take back the last edit and make it again.

Each answer has a `version`, a text that is different after every change and each time the workbook is opened. Give it back as `expectedVersion`, and a call that would change something is refused if the workbook has changed since. Rows that arrive late and a new calculation don't count as a change.

Three more calls are for a grid with a cell editor:

- **`inputText`** gives the text that somebody would type to get a cell again, such as `1/15/2026`, `12%` or `'007`. It is `undefined` while the cell isn't loaded.
- **`setLocales`** passes the number locales of the columns, so that numbers can be typed and shown in other languages than English, German and French.
- **`lastUsedCell`** gives the row and the column where the used part of a sheet ends, for Ctrl+End. As in Excel, cells and columns count that only have a format.

An entered text with a line break turns on Wrap Text for its cell, as in Excel.

A `CellStore` now needs `crypto.getRandomValues`, which every browser and Node.js have; without it, `new CellStore()` throws.

`packCellBlock` packs many cells for `edit` and `check`, so that a large paste needs no JSON for its cells. A block holds values and formulas, no formats yet.

Don't use these calls together with the older ones that change cells, such as `setSparseBlock`, on the same `CellStore`: `undo` and `version` don't know what the older ones changed. The grid doesn't use the new calls yet.
