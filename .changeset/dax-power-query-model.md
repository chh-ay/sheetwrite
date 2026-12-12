---
"@sheetwrite/xlsx": minor
---

Data model: a model table whose worksheet table a saved query fills is written as Excel writes a query loaded to a table and to the Data Model, when export has a Power Query codec. Excel's model loads the table through the query, with a data source whose connection string is encrypted with the model's key as Excel encrypts it, and the worksheet table is filled from the model. The model stores the table's values, so Excel shows them, and the pivots and measures over them, before a refresh, and Refresh runs the query. Relationships, measures, calculated columns and hierarchies on such a table work as on any model table, and a workbook with saved queries no longer keeps its data model in Sheetwrite metadata only. A file Sheetwrite wrote this way is written the same way again after a reopen.
