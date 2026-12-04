---
"@sheetwrite/core": minor
---

A right-to-left sheet (`Sheet.rightToLeft`, XLSX `<sheetView rightToLeft="1">`) shows as Excel shows it, and **Page Layout › Sheet Right-to-Left** turns it on and off:

- Column A is at the right edge, the row numbers on the right and the vertical scroll bar on the left. Frozen panes, the selection, the fill handle, filter buttons, list arrows, notes, charts and the cell editor follow the mirrored cells, and pointer, touch and Right and Left Arrow move toward the screen side they name.
- Text, charts and custom cell renderers draw as on any sheet. General alignment puts numbers at the left of a right-to-left sheet's cells, and on every sheet aligns text by its first letter's direction, so Hebrew and Arabic text sits at the right, as in Excel.
- `grid.actions.sheetRightToLeft()` runs the command; its command state is `sheetRightToLeft`. Like the sheet's zoom it is view state and takes no undo step.
- The selected ribbon tab always shows its whole name: when it alone does not fit, as Page Layout on a phone, the compact ribbon's Shortcuts button gives way to it; File › Options › Keyboard Shortcuts opens the same panel.
