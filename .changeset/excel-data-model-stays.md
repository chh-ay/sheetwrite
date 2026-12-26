---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": minor
---

Saving a workbook keeps Excel's data model as Excel wrote it until somebody changes the data model itself. Before, a note, a wider column or a changed number on a sheet with one of its tables removed the data model from the saved file, and a table that was added to the data model without a query lost it with every save.

**Breaking:** `XlsxSourceDataModel` no longer has `sheets`, because changed cells don't matter any more. `XlsxSourceDefinedName` has the optional `worksheetTable`, the table that a hidden name of the model stands for.
