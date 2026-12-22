---
"@sheetwrite/core": minor
"@sheetwrite/charts": minor
"@sheetwrite/xlsx": minor
---

PivotCharts made in Excel open as charts over their pivot. They follow the pivot's filters, sorting and source, can be edited, keep Excel's colors and combo types, and export as PivotCharts again. A chart can show a pivot on any sheet, not only its own (`ChartDefinition.pivot`), and the new `pivotSeries` gives single series of such a chart their own format, which stays with its item. Exporting a snapshot with a chart over a pivot now writes the chart's values; before, only an export from a grid or a store did.
