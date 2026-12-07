---
"@sheetwrite/xlsx": patch
---

A workbook whose saved query loads to a table opens in Excel without a repair. Excel removed such a table ("Removed Feature: Table from /xl/tables/table1.xml part") because the export lacked what Excel writes for a Power Query table: the hidden `ExternalData_N` name of its range, an AutoFilter, each column's `uniqueName`, and the query's fill details in the Power Query metadata (that it loads to that table, with its columns and row count). The export now writes them as Excel does, and an import no longer keeps the hidden range names as defined names, so a re-export writes each once.
