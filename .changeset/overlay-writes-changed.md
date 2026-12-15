---
"@sheetwrite/core": patch
---

Scrolling and resizing with a cell selected repaint less. The marks over the cells (the active cell's ring, the selection and the fill handle) now change only the parts that move, so a row or column resize and a scroll with a cell selected cost about what they did in 0.7, before the grid opened with an active cell.
