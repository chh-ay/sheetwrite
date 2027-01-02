---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

A saved XLSX file keeps defined names that are spelled like a function. `=MAX(Rate,1)` with a name `Rate` was written as if `Rate` were the function RATE, and Excel showed `#VALUE!` without a message. Files that were saved like that open correctly in Sheetwrite; save them again to repair them for Excel.

If you call the engine yourself: `exportXlsxFormulas` takes the workbook's defined names after the table, as a list (`[]` without names), and `formulasForXlsxExport` takes them as `definedNames`.
