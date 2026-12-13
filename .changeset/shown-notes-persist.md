---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A note shown with Show/Hide Note is saved with the workbook, as in Excel. `CellNote.visible` holds it, and the `setNote` operation's `visible` sets it as one undoable change. Editing a note's text keeps it shown or hidden. XLSX export writes a shown note as Excel does, with `<x:Visible/>` in its VML shape, and import reads it, so a note shown in Excel shows in the grid. Show All Notes stays a display setting for the session.

On a phone, the ribbon's More tabs menu no longer closes as it opens when the page is scrolled to the ribbon: its popups are fixed before they are attached, so the browser's scroll anchoring no longer scrolls the page under them.
