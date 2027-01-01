---
"@sheetwrite/wasm": minor
---

`CellStore` has four new calls that change a workbook as a whole: `edit`, `check`, `undo` and `redo`. They take and return JSON.

- **`edit`** makes all the edits of a list, or none of them when one is refused. The answer says which cells were written or moved, and names each problem.
- **`check`** gives the same answer and changes nothing.
- **`undo` and `redo`** take back the last edit and make it again.

`packCellBlock` packs many cells for `edit` and `check`, so that a large paste needs no JSON for its cells. It throws a `RangeError` when the lists of a block don't fit together, such as a cell whose text isn't in `texts`. A block can hold formats as well, but `edit` and `check` take only values and formulas so far.

Don't use these calls together with the older ones that change cells, such as `setSparseBlock`, on the same `CellStore`: `undo` doesn't know what the older ones changed. The grid doesn't use the new calls yet.
