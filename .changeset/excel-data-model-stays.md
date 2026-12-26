---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": minor
---

Saving a workbook keeps Excel's data model as Excel wrote it until somebody changes the data model itself. Before, a note, a wider column or a changed number on a sheet with one of its tables removed the data model from the saved file, and a table that was added to the data model without a query lost it with every save.

Pivots over the data model stay pivots, too, and refresh from Excel's own model. If a change to the model means that Excel can't refresh a table from its query any more, or that something is missing from the file, the warning says so in a plain sentence.

**Breaking:** `XlsxSourceDataModel` no longer has `sheets`, because changed cells don't matter any more. `XlsxSourceDefinedName` and `XlsxSourceModelTable` have the optional `worksheetTable`, the worksheet table that a hidden name or a table of the model stands for.
