---
"@sheetwrite/core": patch
---

`toXlsxWorkbook` and `toXlsxWorkbookStream` given a plain workbook snapshot now write the rows its AutoFilters and table filters hide as hidden rows, as they already did for a grid. Excel shows every row of a filtered table whose rows are not hidden, so a workbook read from Excel and saved again showed its table unfiltered, though its slicer still selected North.
