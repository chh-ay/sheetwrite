---
"@sheetwrite/core": patch
---

`grid.beginEdit(row, col)` on a cell outside the view scrolls the grid to that cell and opens the editor there. The browser used to scroll the grid's own box instead, which shifted the headers and cells and left the editor in blank space.
