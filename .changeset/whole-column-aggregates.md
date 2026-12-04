---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
---

Aggregates over whole columns work on sheets as tall as Excel's, as in Excel, which has no range-size error. `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN`, `MAX`, `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS`, `MINIFS` and `SUMPRODUCT` over ranges of values now read the cells in place with no cell limit; `=SUM(A:E)` on a sheet of 1,048,576 rows returned `#NUM!` before. A function that copies its range values, such as `MEDIAN`, still stops at 4,194,304 cells with `#NUM!`. CSV and TSV import and export accept Excel's 1,048,576 rows and 4,194,304 cells, as XLSX does (both were 1,000,000).
