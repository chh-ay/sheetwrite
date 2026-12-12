---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": minor
---

An Excel workbook whose data model has a table that Power Query loads is saved with its model intact. A table loaded to a worksheet table and to the Data Model reads as that worksheet table, with its measures and relationships. A table loaded only into the Data Model ("Only Create Connection" and "Add to Data Model") keeps its data, measures, relationships and PivotTables in Excel's model, which a save writes back unchanged while the data model, the saved queries and the sheets of the model's tables are as opened. After a change there, the save writes Sheetwrite's model and reports each table only Excel's model held with the new warning code `model-loss`, whose `lost` field says what is lost. `grid.confirmXlsxExport(warnings)` asks the user before such a file is written, as Excel's compatibility checker does.
