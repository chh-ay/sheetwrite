---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Charts over a pivot, dashboard pivots and their XLSX export now find the value field of every cell when the pivot has several values before its column field or on rows. Before, a chart limited to one value could plot another value's columns, and cells could show another value's number format. Blank lines after items and a field's own subtotals no longer add points to such a chart.
