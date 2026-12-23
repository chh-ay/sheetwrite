---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
"@sheetwrite/wasm": minor
---

XLSX export writes the cells of an open workbook straight from the engine, a few rows at a time. A large workbook takes about half the time, and the page keeps reacting while the file is made. Exporting a `WorkbookSnapshot` takes longer than before, because it is opened as a workbook first: if you have the store, pass that to `toXlsxWorkbook`. Users and your app can go on editing meanwhile: the file has the workbook as it was when the export started writing, also when it is read as a stream.

A file has more of what the grid shows:

- An export waits for functions and data model rows that are still loading. Before, their formulas and pivot tables could be missing their values.
- A plain `WorkbookSnapshot` is exported with the results of its formulas.
- A pivot table's cells are its current output alone. Before, rows of an older, longer output could stay below it, and the label in its corner was missing.
- A formula whose text result reads like an error, such as `"#VALUE!"`, stays a text.

**Breaking:** the options `compression` and `resourceLimits.maxSharedStrings` are gone. Every export gives the same bytes in every runtime, as `"deterministic"` did, and is faster than `"native"` was. `resourceLimits.maxOutputBytes` counts the bytes of the finished file, and `maxTotalUncompressedBytes` and `maxEntryUncompressedBytes` count what the file unpacks to. An export from a grid isn't refused any more because its snapshot would be too large.
