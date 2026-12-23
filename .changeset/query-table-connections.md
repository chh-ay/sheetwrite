---
"@sheetwrite/xlsx": patch
---

An exported `.xlsx` file with both a data model and a table filled by Power Query opens in Excel again. Before, the export could leave out the connection that fills the table, and Excel refused the file.

If the export can't write that connection, the table is saved as values and `onWarning` reports it with the code `query-loss`.
