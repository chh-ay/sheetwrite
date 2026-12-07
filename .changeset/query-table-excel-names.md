---
"@sheetwrite/xlsx": patch
---

A workbook with a saved query opens in Excel without a repair. Excel removed the query table of the query's output table and its Refresh All left the table as saved. The export now writes the query table as Excel does: each column of the output table has a `uniqueName`, and the query table's cells have their hidden sheet-level name `ExternalData_<n>`.
