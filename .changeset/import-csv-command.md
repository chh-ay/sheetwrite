---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

**File › Import CSV** opens a CSV, TSV or text file in the grid. A window shows the first rows with each column's type and lets the user correct the encoding, the delimiter, the type detection and the language of the numbers and dates. `grid.actions.importCsv()` and the toolbar action `importCsv` run the same command.

- Import CSV and Import XLSX ask before a file replaces a workbook that holds something, and offer to export it first. Import XLSX replaced it without a question.
- `openCsv(source, { rowsPastLimit: "leaveOut" })` opens the first rows of a file with more rows than `limits.maxRows`, and reports a problem `rows-left-out`.
- The ribbon's **File** tab now shows without the XLSX add-on too.
