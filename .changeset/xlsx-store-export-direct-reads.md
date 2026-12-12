---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Saving a grid or a store as XLSX validates the workbook faster. Core builds that snapshot itself from the store, every part a fresh copy, so the XLSX writer now checks it with direct reads, as the reader checks the workbook it built, instead of proving each field of each cell a plain data property. The size limit, the type checks and the errors are the same, and a snapshot your code passes to `toXlsxWorkbook` still gets the full check. On a workbook of a million cells (100,000 rows by 10 columns, 200,000 formulas), a save from a store took 1,686 ms instead of 2,224 ms in Bun and 2,044 ms instead of 2,200 ms in Node (medians of 7); in Chromium the difference was within the noise of the run.
