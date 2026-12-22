---
"@sheetwrite/core": minor
"@sheetwrite/queries": minor
"@sheetwrite/wasm": minor
---

CSV and TSV files open as workbooks and are written as streams, through the engine:

- `openCsv(source, options?)` reads a file, bytes, a stream or text into a new workbook with one sheet, which `createGrid(container, { workbook })` shows. It finds the delimiter (comma, semicolon, tab, pipe or a `sep=` line) and the encoding (UTF-8, UTF-16 or Windows-1252), and gives each column its type. Identifiers such as `00123` and numbers of 16 digits or more stay text, and so does `3,14159` in a file read as `en-US`; `fieldConversion: "likeExcel"` reads a file as Excel opens it.
- `problems` lists everything that was guessed or did not fit, each with its cell: a guessed delimiter, bytes that are no character, a quote that never closes, rows of unequal length, fields that do not have their column's type.
- `previewCsv(source, options?)` returns the delimiter, encoding, column types and first rows, and imports nothing.
- `exportCsv(workbook, options?)` writes a sheet, its view or a range as a stream or as text, with any delimiter, line end and encoding. It writes exact values, the text the cells show, or formulas.
- `createGrid` accepts a workbook that already exists as `workbook`. The grid does not dispose it.

**Breaking:** `fromCsv`, `parseCsv`, `toCsv`, `toCsvStream`, `toTsv`, `toTsvStream` and the `DelimitedText…` types and errors are gone.

- `fromCsv(text, columns)` becomes `openCsv(text, { columnRules: ["text", "number"] })`. The first line is now the sheet's first row, not the column names.
- `toCsv(sheet, store)` becomes `exportCsv(store, { sheet: sheet.id }).readAllText()`, and `toTsv(range, store)` becomes `exportCsv(store, { scope: { range }, delimiter: "\t" }).readAllText()`. `toCsvStream` and `toTsvStream` become `.stream`. For the column names in the first row, pass them as `headerRow`.
- **Changed default:** text that starts with `=`, `+`, `-`, `@`, a tab or a carriage return is written exactly as it is; 0.8.1 put a `'` before it. `exportCsv(store, { prefixFormulaLikeText: true })` brings that back. Use it when the file holds text typed by people you don't trust and will be opened in a spreadsheet app. The report's `problems` counts the texts that start with `=`, `+`, `-` or `@` either way, and names the first ten.
- **Changed default:** copied cells follow the same rule. Text such as `=1+1` reaches other apps exactly as it is, without the `'` that 0.8.1 put before it. To get the `'`, use `exportCsv(store, { scope: { range }, delimiter: "\t", prefixFormulaLikeText: true })`.
- Pasted text from elsewhere that reads as a formula, such as `=SUM(A1)`, is stored as exactly that text and still never runs; 0.8.1 stored it with a `'` before it.
- `grid.exportCsv(filename)` becomes `grid.downloadCsv(filename)` and returns a promise with what it wrote. The action `exportCsv` of `grid.actions`, context menus and toolbars becomes `downloadCsv` too.
- A query's CSV source can also be UTF-16 when the file starts with a byte order mark.
- A file past a limit fails with a `SheetwriteError` whose `code` is `resource-limit`; `context` names the limit and the cell.
