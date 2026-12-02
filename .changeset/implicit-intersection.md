---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Formulas accept Excel's implicit intersection operator `@`, which was a syntax error before: `=@A1:A10` returns the cell in the formula's row, and `=@SEQUENCE(3)` returns the top-left value, as in Excel. XLSX import reads a formula that the file does not mark as a dynamic array the way Excel does, with implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns one value instead of spilling, `=SUM(A1:A3*B1:B3)` as `=SUM(@A1:A3*@B1:B3)`, and Excel's `_xlfn.SINGLE(A1:A10)` reads as `@A1:A10` instead of `#NAME?`. A workbook that an earlier Sheetwrite saved with such a formula opens with `@` where Excel shows it. A legacy array formula (Ctrl+Shift+Enter) imports as a formula that spills from its first cell instead of inert text, and a data table keeps the values Excel saved, its first cell's included. Export writes a formula that reads a range as an array where Excel would intersect it, such as `=SUM(A1:A3*B1:B3)`, as a dynamic array, so Excel computes the same result; it leaves out an `@` that Excel shows anyway and writes any other as `_xlfn.SINGLE`. Export also writes `AVG` and `POW` as `AVERAGE` and `POWER`, which Excel showed as `#NAME?`. `formulasFromXlsx` takes a `legacy` flag for formulas without dynamic-array metadata, `convertXlsxFormulas` takes the same flag after `exporting`, and `XlsxFormulaEngine.convert` takes the direction `"import-legacy"`.
