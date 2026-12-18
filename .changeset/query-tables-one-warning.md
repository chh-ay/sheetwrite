---
"@sheetwrite/xlsx": patch
---

Opening a workbook whose tables Excel fills from queries, such as Power Query, gives one warning that names every such table, instead of one warning per table. It says what happens: the tables' data is imported, the query links are kept so Excel can refresh them after export, and Sheetwrite does not refresh them.
