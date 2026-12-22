---
"@sheetwrite/core": minor
---

Rows and columns can be dragged to another place. Select whole rows or columns and drag the six dots on their header; a line shows where they land, and the drop is one undo step. The cell menu has Move Up, Move Down, Move Left and Move Right for the same, and Alt+Shift+Up and Alt+Shift+Down move rows. In code, call `grid.actions.moveRowUp()`, `moveRowDown()`, `moveColumnLeft()` or `moveColumnRight()`.
