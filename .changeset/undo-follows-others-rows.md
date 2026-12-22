---
"@sheetwrite/core": patch
---

Undo and redo follow someone else's row and column edits for settings too. You hid row 5, someone else deleted row 1, and your undo left the row hidden. Now undo finds hidden rows, row heights, row groups, frozen rows and columns, filters, conditional formats, data validation and range names where they are by then. Before, it left them out without saying so.
