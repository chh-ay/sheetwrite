---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

File > Open loads a large workbook faster. The XLSX reader validates the snapshot it builds, and the store that loaded it then validated every cell a second time. The grid's own File > Open now hands the store the reader's check, so the store repeats only the limits of its own options. A snapshot your code passes to `createGridFromSnapshot`, `grid.importWorkbook` or `SheetwriteStore.fromSnapshot` is validated in full, as before, and so is one read with `fromXlsxWorkbook`.
