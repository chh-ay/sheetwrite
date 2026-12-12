---
"@sheetwrite/xlsx": patch
---

A kept PivotTable that an XLSX export drops after an edit, such as Excel's own PivotTable over its data model, is now reported with `lost`, so `grid.confirmXlsxExport(warnings)` asks before the file is written. Its last values stay as cells.
