---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A grid opens with an active cell, as Excel does, so commands that need a selection, such as Data Validation, work before the first click. Each sheet opens on the cell it was saved with, else on its top-left cell, and opening the grid does not take the page's focus. The saved cell is `Sheet.activeCell`: XLSX import reads Excel's `<selection activeCell>` from the sheet view's active pane, and `grid.exportSnapshot()` and an XLSX export of the grid write each sheet's current active cell. It is view state: moving the selection is no document change, so it makes no undo step and no collaborator sees it.

Frozen rows and columns stay in the grid's accessibility tree however far the other cells scroll, as they stay on screen.
