---
"@sheetwrite/core": minor
---

`grid.importWorkbook` keeps the grid's custom functions. After an import, every formula that called one showed `#NAME?`, in the imported workbook and in new cells.

It also takes a filled `SheetwriteStore`, so a CSV file opens in a grid that is already on the page: `grid.importWorkbook(async (signal) => (await openCsv(file, { signal })).workbook)`. The store belongs to the grid from then on. An import that is refused reports the operation `workbook-import` instead of `xlsx-import`.

Dialogs open centred in the window, and large ones no longer reach past the edge of a phone's screen.
