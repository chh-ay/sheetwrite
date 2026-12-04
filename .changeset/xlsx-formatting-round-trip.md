---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

XLSX files keep Excel's formatting and sheet views that import used to drop with a warning, and export writes them back as Excel wrote them:

- **Underlines.** `CellStyle.underline` takes Excel's Double, Single Accounting and Double Accounting underlines as `"double"`, `"singleAccounting"` and `"doubleAccounting"`; `true` stays Single.
- **Diagonal borders.** `CellBorders.diagonal` is Excel's diagonal line, with `up` and `down` for the corners it runs between.
- **Pattern and gradient fills.** `CellStyle.patternStyle` and `patternColor` are Excel's 17 pattern styles in their pattern color over `backgroundColor`, and `CellStyle.gradientFill` is Excel's Fill Effects gradient, linear or path. Fill Color and No Fill replace a pattern or a gradient, as in Excel.
- **Sheet views.** `Sheet.zoom`, `Sheet.rightToLeft` and `Sheet.split` keep each sheet's zoom, Sheet Right-to-Left and split panes. They are view state, saved with the sheet as `activeCell` is.
- **Print areas and titles.** `_xlnm.Print_Area` and `_xlnm.Print_Titles` import as the sheet-scoped names `Print_Area` and `Print_Titles`, as Excel's Name Manager lists them, and export as Excel's names again.

Snapshots and the document protocol carry the new fields, so a host can read and set them.
