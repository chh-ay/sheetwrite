---
"@sheetwrite/core": patch
---

Escape closes an open ribbon popup only while the focus is still where it was when the popup opened. Before, a popup left open on one grid (opened by a tap, which leaves the focus in the grid) took the Escape pressed in another grid's formula bar or cell editor on the same page, so that bar kept its draft instead of restoring the cell's value.
