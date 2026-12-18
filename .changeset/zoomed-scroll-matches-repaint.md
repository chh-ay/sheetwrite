---
"@sheetwrite/core": patch
---

At a zoom other than 100%, scrolling sideways no longer leaves column edges, the row numbers' edge or underlines a shade off from what the grid draws when it repaints the whole sheet. At such a zoom, the column header's height and the row number column's width are now rounded to whole pixels.
