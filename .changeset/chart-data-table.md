---
"@sheetwrite/core": minor
"@sheetwrite/charts": minor
"@sheetwrite/xlsx": minor
---

Charts take Excel's data table. Chart Elements › Data Table and Add Chart Element › Data Table (None, With Legend Keys, No Legend Keys) show the values in a table under the plot area of a column, bar, line or area chart, a column per category and a row per series, drawn as Excel draws it. Quick Layout 5 adds one with legend keys. The new `dataTable` field holds it, with its legend keys and its horizontal, vertical and outline borders, and XLSX writes and reads it as `c:dTable`.
