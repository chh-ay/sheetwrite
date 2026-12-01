---
"@sheetwrite/core": patch
---

The name box takes a union of references, such as `A1:A12,E1:E12,G1:G12`, and selects each range as one multi-range selection whose first cell is the active cell, as Excel does; on a phone this is how to select several ranges. It shows the defined name that refers to exactly the selected range, a name scoped to the sheet first, in place of the top-left cell's address, also after going to or defining the name. With a mouse the name box is wider, so it fits a name of about 11 characters as Excel's does; a longer name ends in an ellipsis and shows whole in its tooltip.
