---
"@sheetwrite/core": patch
---

Touch users can edit charts and reach the cell menu without a long press, which iOS does not turn into a menu. On a touch screen, a selected chart shows an Edit chart button that opens the Chart panel, and a tap on the selected chart opens its menu (Edit chart, Delete chart). A tap on the active cell opens the cell menu over the selection, as in Excel for iPad, so New Note, Edit Note, Show Field List and the other menu commands work on an iPhone or iPad; a double tap still edits. The cell menu also gains Excel's Open Hyperlink on a linked cell, which emits `hyperlink-activate` as Ctrl+click does, and is left out when `hyperlinkActivation` is `"disabled"`.
