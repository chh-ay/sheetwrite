---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

The engine reads the cells and formulas of an `.xlsx` file. Some files read differently, mostly as Excel reads them:

- The cells of a shared formula all use the text of its first cell.
- Of two array formulas that need the same cells, the first one spills; the other cells keep the values saved in the file.
- A file with a table that has the name of a defined name is refused. Before, the table was dropped.
- Times and durations in a workbook with 1904 dates no longer move by four years.

A refused file now names the part and the byte where reading stopped. The limits `maxXmlElements` and `maxXmlTextBytes` no longer count the cells of a worksheet; `maxCells` still does.
