---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A collapsed pivot item above several values keeps one row or column per value, as in Excel. Before, it showed one empty row or column, and its numbers were missing in the pivot, in charts over it and in the XLSX export. Insert Blank Line after Each Item now also adds the line after items that have only the values below them.
