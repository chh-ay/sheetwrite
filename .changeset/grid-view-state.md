---
"@sheetwrite/core": minor
---

`grid.getViewState()` returns what a person sees of the workbook as plain JSON: the active sheet, and each sheet's selection, scroll and zoom. `grid.restoreViewState(state)` gives it back after a reload. A sheet you switch away from and back to now keeps its selection on the same cells and its scroll on the same top-left cell, even when rows were hidden, sorted or filtered or the zoom changed in between.

`grid.getScrollPosition()` and `grid.setScrollPosition(position)` read and set the active sheet's scroll as the top-left cell of its scrolling pane, as Excel saves `topLeftCell`, plus how far into that cell at 100 % zoom, so it holds at any zoom and in a right-to-left sheet. Rows are sheet rows, so a sort or filter applied since leaves the selection on the same cells, and a row hidden since scrolls to the top of the next row that shows. Rows clamp to the sheet's last row, columns to the grid's last column, and zoom to 0.1–4. Sheets the workbook lacks or hides are skipped. A value that is not a view state applies none of it and throws a `SheetwriteError` naming the first field that is wrong.
