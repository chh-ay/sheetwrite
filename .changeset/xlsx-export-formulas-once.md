---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

XLSX export reads each formula once: the new engine export `exportXlsxFormulas` and its helper `formulasForXlsxExport(engine, formulas)` return the XLSX spelling and the dynamic-array formulas together, and core's `XlsxFormulaEngine` has the matching `exportFormulas(formulas)`. Export no longer calls `convertXlsxFormulas` and `xlsxArrayFormulas` on the same formulas.
