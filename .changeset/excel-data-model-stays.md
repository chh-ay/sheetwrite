---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": minor
---

Saving a workbook keeps Excel's data model as Excel wrote it until somebody changes the data model itself. Before, a note, a wider column or a changed number on a sheet with one of its tables removed the data model from the saved file, and a table that was added to the data model without a query lost it with every save.

The data model also stays when a table that it loaded is renamed or deleted, or its sheet is, as in Excel: the model keeps the rows, and pivots and measures go on reading them. Workbooks in which Excel did this open with the table, its relationships and its measures. Pivots over the data model stay pivots, too, and refresh from Excel's own model, with the names that their summaries have there. Moving, renaming, restyling or removing such a pivot, or inserting a row above it, leaves the data model alone; only a pivot that needs a new column or summary changes it. Without a data model, the saved file has no connection to one any more; Excel refused such files. Whenever the saved file doesn't have Excel's data model as Excel wrote it, for example after a new measure, the warning says so in a plain sentence with `lost`, and `Grid.confirmXlsxExport` asks before the file is written. Such a warning also arrives when there are more than 64 others. The same holds for a table that Excel can't refresh from its query any more, and for a pivot over the data model that can only be saved as cells.

A data model over 64 MB stays in the grid and in the saved file, if you raised `maxPreservedBytes` to open it. Before, the grid dropped it, and the save named a wrong reason.

A measure with two minus signs in a row, such as `=SUM(Orders[Amount])--1`, isn't written to Excel's data model any more: Excel reads everything after them as a comment, and the result was wrong. A warning names the measure.

**Breaking:** `XlsxSourceDataModel` no longer has `sheets`, because changed cells don't matter any more, and it has `pivots`, the PivotTables over the data model that the opened file held, and `needs`, the columns and summaries that they needed. `XlsxSourceDefinedName` and `XlsxSourceModelTable` have the optional `worksheetTable`, the worksheet table that a hidden name or a table of the model stands for, and `XlsxSourceModelTable` also its name at import, `worksheetTableName`.
