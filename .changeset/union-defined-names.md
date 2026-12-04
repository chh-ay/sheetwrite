---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/xlsx": patch
---

A defined name can refer to a union of areas, as in Excel: `Sheet1!$A$1,Sheet1!$B$2:$B$3`, written without parentheses as Name Manager and XLSX files hold it. The functions that read a union read every area of the name (`SUM`, `COUNT`, `LARGE` and the others), `INDEX` picks an area with `area_num`, `AREAS` counts them, and the name in a value position is `#VALUE!`. XLSX import keeps such a name, where it used to drop it with an `unsupported-feature` warning, and export writes it back as Excel wrote it.
