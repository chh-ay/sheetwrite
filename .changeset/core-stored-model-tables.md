---
"@sheetwrite/core": minor
---

A workbook's data model may hold stored tables: read-only tables whose rows only Excel's data model has, such as a Power Query query loaded only to the Data Model. `DataModel.storedTables` lists them (`StoredTable`: name, row count, columns and their types); measures, calculated columns, relationships, hierarchies, date tables and model pivots name one by its ID as they name a workbook table. A store reads their rows from the workbook's kept data model part each time it loads the workbook, through the XLSX add-on's new `modelStore` part (`XlsxModelStoreReader`), and `store.getStoredTableStatus(id)` says whether they are loading, ready, or unavailable and why. A pivot or measure over an unavailable table shows `#N/A`, as for a missing table. Until Sheetwrite writes stored tables back, an XLSX export after a change to such a model still asks before it drops Excel's model.
