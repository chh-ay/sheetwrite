---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Undo of deleted or moved rows and columns brings back everything they took, as in Excel:

- **Formulas:** `=SUM(C1:C10)` is `=SUM(C1:C10)` again after row 10 is deleted and restored, and `=F1` no longer stays `=#REF!`. This holds on every sheet and for table references.
- **Around the cells:** names, tables, notes, links, merges, row heights, conditional formats, validation rules and protected ranges.
- **A refused transaction** that deleted rows on the way leaves the document as it was.

References change as Excel changes them:

- A range loses an end that is cut to another sheet: with B1 cut away, `=SUM(B1:B9)` is `=SUM(B2:B9)`.
- `=SUM(A5:A1048576)` becomes `=SUM(A4:A1048576)` when row 1 is deleted, and no longer `=SUM(A4:A1048575)`.
- A name whose cells are deleted or pasted over stays and reads `#REF!`. Before, a deleted one was gone and its formulas read `#NAME?`.

Undo leaves a note, merge, name, rule or setting alone when someone else has changed it since. If they added, deleted or moved rows or columns in the meantime, cells, formulas, notes, merges and row heights come back in their new place; a name whose cells you deleted is left out. A cell into which someone else has sorted another value stays as it is.

A refused undo stays in the list when it can work later, for example once rows are loaded. One that is too large never can, so it is given up with a message, as before. If it moved cells, the steps before it go too, because they would write to the wrong cells.

Two fixes on the way: a formula that spilled from another sheet and became `#REF!` left its old values below it, and a merge could shrink to a single cell.

In `@sheetwrite/wasm`, `addRows`, `removeRows`, `insertCols` and `removeCols` return the formulas that undo has to write again (`LostFormulas`), or `undefined` when they refuse, instead of `true` or `false`. `moveLosses` and `moveCellsLosses` return `MoveLosses`. `rangeAfterCellMove` is new.
