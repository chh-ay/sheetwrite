---
"@sheetwrite/core": minor
---

Dialogs share one anatomy. The title is a 16 px heading over the body with no rule between them, the close button is compact in the header's corner, the body and the buttons sit 20 px from the sides (16 px on a phone), and OK, Cancel and the other answers share one width. Field labels take the secondary ink and section headings the strong weight.

On a phone a large dialog (Format Cells, the Rules Manager, Sort, Data Validation) is a sheet from the bottom edge, as tall as its content up to the screen, so a short dialog leaves the grid in view; past the screen's height the body scrolls between the header and the buttons.

Format Cells' tabs are an underline strip (`.sheetwrite-dialog-tabs`, `.sheetwrite-dialog-tab`) instead of a segmented control: each label stays on one line, and on a narrow screen the strip scrolls and keeps the shown tab in view. A host that styled the tabs through `.sheetwrite-segmented` restyles them through the new classes.

The Rules Manager's list and Sort's levels share the list anatomy: a frame with no padding of its own, the same cell padding on every row and the header, and full-bleed dividers, so the header sits as far from the first row as each row from the next. The Rules Manager's Format and Stop If True columns are centred under their headers.
