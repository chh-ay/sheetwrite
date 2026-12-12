---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Saving a grid or a store as XLSX validates the workbook faster. Core builds that snapshot itself from the store, every part a fresh copy, so the XLSX writer now checks it with direct reads, as the reader checks the workbook it built, instead of proving each field of each cell a plain data property. The size limit, the type checks and the errors are the same, and a snapshot your code passes to `toXlsxWorkbook` still gets the full check. On a workbook of a million cells this takes about 500 ms off a 2,100 ms export in Bun.
