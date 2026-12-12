---
"@sheetwrite/wasm": minor
---

The engine holds read-only model tables whose rows only Excel's data model has, sent as Excel stores them: `setStoredTable`, then `setStoredTextColumn`, `setStoredNumberColumn` or `setStoredArithmeticColumn` for each column (Excel's data identifier of each row with the column's values by identifier, or Excel's value encoding), and `clearStoredTables`. They come with the pivot family. Measures, calculated columns, relationships to and from workbook tables, and model pivots read a stored table by its ID as they read a workbook table, and `memoryStats` counts its columns.
