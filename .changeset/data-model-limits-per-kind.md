---
"@sheetwrite/wasm": patch
---

A workbook opens when its data model holds more than 1,024 relationships, measures, calculated columns and date tables in all. Each kind may have 1,024, as before; the engine wrongly counted all of them together.

`CellStore.setStoredTable()` returns nothing now. It returned `false` past limits that are checked before the call. If you use the engine package alone, check the sizes yourself: at most 1,024 tables of 16,384 columns.
