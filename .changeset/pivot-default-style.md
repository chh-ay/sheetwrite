---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Pivots draw in Excel's default PivotTable style, PivotStyleLight16, so a pivot stands out from plain cells: a light Accent 1 header row with a line under it, bold subtotal rows, a bold Grand Total row with the header fill and a line over it, a bold Grand Total column, and compact row labels indented one level per row field. The colours are tinted toward the grid's background, so they read in light and dark themes, and they draw under the cells' own formats. A dashboard's pivot view draws the same style. The new `PivotDefinition.style` (`PivotStyle`) holds the style name and Excel's PivotTable Style Options: `rowHeaders`, `columnHeaders`, `bandedRows` and `bandedColumns`. XLSX import keeps a pivot's `pivotTableStyleInfo` name and options, and export writes them. The new `CellStyle.indent` is Excel's Format Cells indent level (0 to 250); the grid paints it and XLSX keeps it as `<alignment indent>`.
