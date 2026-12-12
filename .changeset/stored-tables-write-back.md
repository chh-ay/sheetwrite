---
"@sheetwrite/xlsx": minor
---

A workbook whose Power Query queries load tables only into Excel's Data Model keeps those tables when you change its data model in Sheetwrite (add a measure, a relationship, a hierarchy or a calculated column). Export writes each one back into the model as Excel loads such a query: bound to the query's connection, with the rows Excel stored, in Excel's order. Excel then opens the file without a repair, lists the table, and Refresh runs the query again. Only a table that can't be written back that way still raises the `model-loss` warning that `grid.confirmXlsxExport` lists before the file is written: one loaded by a source other than Power Query, one whose rows can't be read, or one whose query is no longer in the workbook. Tables over 1,048,576 rows are written in segments of that size, as Excel cuts them.

A calculated column now records the type of its values in the model, as Excel does. Before, Excel held the column as needing a recalculation, and a measure saved over it failed until the model was refreshed. A data model that Sheetwrite writes again after an edit to a saved query keeps its connections part linked to the workbook.
