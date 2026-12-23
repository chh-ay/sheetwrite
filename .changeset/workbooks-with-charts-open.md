---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

**Large workbooks with charts open with much less memory.** Until now a single chart or table slicer sent all cells of the file through JavaScript when it was opened with File > Open. Now they stay in the engine, as they already did for files without charts. Workbooks with pivot tables or a data model still take the slower way.

File > Open no longer refuses a workbook because its snapshot would be longer than 512 MiB as JSON text. `maxTotalUncompressedBytes` still limits the unpacked file, and `fromXlsxWorkbook` keeps both limits.

- `XlsxSourceDependency.digest` is optional. A file that was opened with File > Open has no fingerprint of its cell values. If you export a snapshot of it without its store, charts and pivot tables that Sheetwrite keeps but can't show are left out, with a warning; export the store or the grid instead. `fromXlsxWorkbook` followed by `toXlsxWorkbook` keeps them as before.
- A store trusts the kept parts of a saved document. If you change cells in a saved document outside a store, remove `workbook.xlsxSource` from it, or a kept chart can show its old values in Excel.
