---
"@sheetwrite/wasm": minor
---

`CellStore` has new calls that work on a workbook as a whole: `edit`, `check`, `undo` and `redo`, which take and return JSON, and `setPermissions`.

- **`edit`** makes all the edits of a list, or none of them when one is refused. The answer says which cells were written or moved, and names each problem.
- **`check`** gives the same answer and changes nothing.
- **`undo` and `redo`** take back the last edit and make it again.
- **`setPermissions`** says which protected ranges the person may change.

Each answer has a `version`, a text that is different after every change and each time the workbook is opened. Give it back as `expectedVersion`, and a call is refused if the workbook has changed since. Rows that arrive late and a new calculation don't count as a change.

A `CellStore` now needs `crypto.getRandomValues`, which every browser and Node.js have; without it, `new CellStore()` throws.

`packCellBlock` packs many cells for `edit` and `check`, so that a large paste needs no JSON for its cells. A block holds values and formulas, no formats yet.

Don't use these calls together with the older ones that change cells, such as `setSparseBlock`, on the same `CellStore`: `undo` and `version` don't know what the older ones changed. The grid doesn't use the new calls yet.
