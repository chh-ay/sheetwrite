---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

An XLSX export now records a PivotTable's real location: the range of the report body written as its cells, and where its first header row, first data row and first data column are. Before, Excel saw a one-cell PivotTable with cells written beside it. The export also sets Excel 2010's option that leaves out the row of the Values field's own label, which matches how Sheetwrite lays out the output. It also records the pivot as created and updated in the current Excel version, as Excel saves a pivot it builds. Before, Excel opened the pivot as an Excel 2007 PivotTable and silently dropped its slicers and timelines. Each worksheet pivot's export now carries the output's `headerRows` and `labelCols`.
