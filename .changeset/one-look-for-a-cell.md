---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
---

A number shows the same text everywhere. `getCellText`, Find, filter lists, the CSV export with `content: "displayText"` and Excel's filter lists in XLSX files skipped a number format in a column's `cellStyle`: with `cellStyle: { numberFormat: "0%" }`, the grid painted `50%` and `getCellText` gave `0.5`. Dragging a date down counts the days when only its column has the date format. Format Cells opens with the fonts, fills and alignment that a cell has from its column, and Recommended PivotTables knows a column as dates by its number format.

**Breaking:** a column's number format has one place, `numberFormat`. Its `cellStyle` can't hold one any more. Saved workbooks and saved edits are converted when they're read.

```ts
// Before
{ key: "share", header: "Share", width: 80, type: "number", cellStyle: { numberFormat: "0%", bold: true } }
// After
{ key: "share", header: "Share", width: 80, type: "number", numberFormat: "0%", cellStyle: { bold: true } }
```
