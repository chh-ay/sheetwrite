---
"@sheetwrite/core": minor
---

The data model's panels list stored tables, the read-only tables only Excel's data model holds. The Data Model panel shows each one after the worksheet tables, marked Read-only, with its row count and, until its rows have loaded, why they are not there yet. The Relationships, Measures, Calculated Columns and Hierarchies pickers name it with the same mark and row count, and PivotTable Fields shows a stored base or related table's row above its fields. Data Model, Relationships and Measures appear for a workbook whose only model table is a stored table, and Insert › PivotTable's "Use this workbook's Data Model" can base a pivot on one. Mark as Date Table accepts a stored table's column only when Excel's model types it as dates, and a relationship's keys on a stored table are checked once its rows have loaded.
