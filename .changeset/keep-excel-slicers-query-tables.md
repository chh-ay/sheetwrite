---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Excel slicers, timelines and query tables survive a Sheetwrite round trip, so Excel opens them working again. XLSX import keeps each slicer and timeline cache, slicers and timelines part and drawing shape as kept parts where it dropped them before, and export lists them again in the `extLst` of `workbook.xml` and of their sheet, with the table, column and sheet numbers of the saved file. A slicer or timeline is kept while the table column it lists, or each kept PivotTable it filters, is kept; otherwise it is dropped with an `unsupported-feature` warning that names it, and its shape leaves the drawing. A slicer over a PivotTable that Sheetwrite reads as a pivot definition is still dropped, because export writes that PivotTable anew. Sheetwrite does not show Excel slicers or apply their filters.

A table that a data connection fills keeps its `queryTable` part: export writes the table as a query table again, with its fields renumbered to the table's columns, so Excel can refresh it from the kept connections. Before, only a Power Query codec wrote a query table. `XlsxSourceGraph` has a new `links` field: the tables, columns and sheets that a kept part names by Excel's numbers.
