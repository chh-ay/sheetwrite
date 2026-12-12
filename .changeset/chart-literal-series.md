---
"@sheetwrite/core": patch
"@sheetwrite/charts": patch
"@sheetwrite/xlsx": patch
---

A chart series can hold its own points instead of reading cells, as Excel's Select Data takes an array constant such as `={1,2,3}`: `ChartSeries.values` and `categories` take a `ChartLiteral`, an array of numbers, text and `null` gaps. XLSX import reads an Excel chart whose series holds literal values or labels (`c:numLit`, `c:strLit`), which it used to drop, and export writes them back as literals.
