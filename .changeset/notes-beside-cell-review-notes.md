---
"@sheetwrite/core": patch
---

The note editor opens beside its cell, as in Excel. On a phone, where neither side of the cell has room, it opens under the cell, or over it near the bottom of the screen, inside the screen and never on the cell. Its accessible name is the cell's reference, such as "Note for B2".

The ribbon has a Review tab with Excel's Notes commands: New Note, Previous Note, Next Note, Show/Hide Note and Show All Notes, each with its own glyph. Previous Note and Next Note step through the workbook's notes by rows and sheets and open each note's editor. Show/Hide Note and Show All Notes keep notes on screen beside their cells for the session, as Excel for the web pins notes. Show/Hide Note is also on the context menu of a cell with a note. Hosts run them with `grid.actions.previousNote()`, `nextNote()`, `showHideNote()` and `showAllNotes()`; the command states `showHideNote` and `showAllNotes` report them.
