---
"@sheetwrite/xlsx": minor
---

XLSX import reads the tables that only Excel's data model holds, such as a Power Query query loaded only to the Data Model, as read-only stored tables (`DataModel.storedTables`), with the measures and relationships Excel's model keeps on them. The add-on's `modelStore` part reads their rows from Excel's column store in a worker of its own, in a chunk loaded only for such a workbook, and on the main thread one column at a time where no worker can start. A model table whose column store can't be read gives an import warning.
