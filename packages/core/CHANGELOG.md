# @sheetwrite/core

## 0.9.0

### Minor Changes

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - Function Arguments and the argument guide say what each argument means, for all arguments of every built-in function: what it is, the values it takes and what happens when you leave it out. A new optional `description` in `FormulaArgumentMetadata` lets custom functions do the same.
  
  - `listFunctions` returns the texts with the built-in functions, and `pairDescription` for the second argument of a pair such as `SUMIFS`'s `criteria_range, criteria`.
  - For the last argument of `LET`, `MAP` and `SWITCH`, which follows arguments that repeat, both meanings are shown.
  - Formula help lists the values of `AGGREGATE`'s `function_num`.
  - The descriptions of `ASC`, `DBCS`, `LENB` and `CELL` no longer promise what these functions don't do.

- [#2381](https://github.com/chh-ay/sheetwrite/pull/2381) [`f522ca7`](https://github.com/chh-ay/sheetwrite/commit/f522ca7d232367a54a63a0139d754d1192e8c058) Thanks [@chh-ay](https://github.com/chh-ay)! - `await createGrid(...)` is the one way to start a grid on a page. It loads the engine by itself.
  
  **Breaking:** `createGrid`, `createGridController` of `@sheetwrite/core/adapter` and `createSpreadsheetShell` of `@sheetwrite/core/shell` return promises. Await them. TypeScript shows each place that uses the result.
  
  ```ts
  // Before
  await initSheetwrite();
  const grid = createGrid(host, { workbook, data });
  
  // After
  const grid = await createGrid(host, { workbook, data });
  ```
  
  A page that only makes a grid no longer needs `await initSheetwrite()`. It stays for code that uses the engine without a grid, such as stores, CSV, XLSX and formulas.
  
  **Breaking:** what `createGrid` threw is now a rejected promise. A `try` around a call without `await` no longer catches it.
  
  **Breaking:** `createGridFromSnapshot` and `SnapshotGridOptions` are gone. Pass the document as `snapshot`, in place of `workbook` and `data`:
  
  ```ts
  // Before
  const grid = createGridFromSnapshot(host, saved, { readOnly: true });
  
  // After
  const grid = await createGrid(host, { snapshot: saved, readOnly: true });
  ```
  
  - `engine: { source, preload, addons }` in the options takes the place of the call before the grid:
  
    ```ts
    // Before
    await initSheetwrite({ source, engine: { preload: ["finance"] }, addons: [chartsAddon()] });
    const grid = createGrid(host, { workbook });
  
    // After
    const grid = await createGrid(host, {
      workbook,
      engine: { source, preload: ["finance"], addons: [chartsAddon()] },
    });
    ```
  
  - `signal: AbortSignal` gives up a start, for example when a view goes away while the engine loads. No grid is made, and the promise rejects with the signal's reason.
  - New types: `CreateGridOptions`, `GridSettings` (the settings without `workbook` and `data`) and `GridStartOptions`.
  
  **Breaking:** `initSheetwrite` takes the same options as `engine`, so `preload` is no longer nested. `EngineOptions` is the type for both, and `InitSheetwriteOptions` is gone:
  
  ```ts
  // Before
  await initSheetwrite({ engine: { preload: ["finance"] }, addons: [chartsAddon()] });
  
  // After
  await initSheetwrite({ preload: ["finance"], addons: [chartsAddon()] });
  ```
  
  **What happens before you listen can be read at any time.** `grid.getLoadProblems()` returns what loading the data found, such as texts that don't fit a number column. `grid.isLoading()` tells whether the rows shown wait for their data source. Before, only the events `data-problem` and `loading-change` told this, and they can come before `await createGrid(...)` gives you the grid. When the worker renderer can't be used, the console now says why.

- [#2291](https://github.com/chh-ay/sheetwrite/pull/2291) [`54c03cc`](https://github.com/chh-ay/sheetwrite/commit/54c03cc8c8059c05abf16b54cbc6dc81d404d892) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell of an XLSX file no longer takes the fill, font, borders, number format or alignment of its column when its own format has none, as in Excel. Black text on a cell without a fill, for example, was unreadable in a column with a black fill, and was saved like that.
  
  The export warns when it writes a typed `#GETTING_DATA` as `#N/A`, because an XLSX file can't hold that error.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell past a sheet's last row or column is empty for formulas, as in Excel, no longer `#REF!`. A sheet opened from an Excel file ends at its last filled row, so formulas that look further down failed: with 8 filled rows, `=A20`, `=A5+A20`, `=SUM(A15:A20)`, `=INDEX(A1:A20,15)` and `=IF(A20="","empty",A20)` were all `#REF!`. They now give 0, the value of A5, 0, 0 and `empty`, and follow when the sheet grows and the cells get values.
  
  This holds for names, other sheets, `OFFSET` and `INDIRECT` as well. A reference past Excel's own edge (row 1,048,576, column `XFD`) stays `#REF!`, and so does one to a deleted sheet, row or column. A reference past the saved cells of a linked workbook also stays `#REF!`, because nobody knows what is there.
  
  **Upgrading:** if your app has sheets of a fixed size and relied on `#REF!` to notice a formula that points outside them, compare the reference with the sheet's `rowCount` and its columns instead.

- [#2314](https://github.com/chh-ay/sheetwrite/pull/2314) [`fa88c91`](https://github.com/chh-ay/sheetwrite/commit/fa88c91e307824950967c0fb817d0660ce635a3e) Thanks [@chh-ay](https://github.com/chh-ay)! - The number format alone decides how a cell reads what is typed, as in Excel. Before, a column's `type` decided too, and the two could disagree: a `text` column was General for Excel, and a `date` column without a format showed plain numbers.
  
  - A cell or column in the Text format `@` keeps `007` as text, typed or pasted as plain text. It opens in the editor as `007`, without an apostrophe.
  - Plain text from another app lands as if typed: each cell keeps its own font, fill and number format. Before, the paste cleared them. One difference from typing and from Excel stays: a formula from another app is stored as text and never runs.
  - A typed percentage, amount or date gets its format in every General cell.
  - An XLSX file keeps a column's number format when one of its cells has another one. Before, the column lost it, and its empty cells became General.
  - A column's filter menu offers Text, Number or Date Filters by the rule we recorded in Excel: the kind with the most cells wins. Before, a value in many cells counted once, TRUE and FALSE counted as text, and so did errors.
  
  **Breaking:** a column has no `type`, and the type `CellFormat` is gone. A column that still has one is refused with a message that says what to use. Workbooks and XLSX files that 0.8 saved are converted when they're opened: a `text` column gets the format `@` and a `date` column `m/d/yyyy`, if they had none. A `text` column with another format, such as `0.00`, now reads `007` as a number.
  
  ```ts
  // Before
  columns: [
    { key: "code", header: "Code", width: 80, type: "text" },
    { key: "day", header: "Day", width: 100, type: "date" },
  ]
  data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] } }
  // After
  columns: [
    { key: "code", header: "Code", width: 80, numberFormat: "@" },
    { key: "day", header: "Day", width: 100, numberFormat: "m/d/yyyy" },
  ]
  data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] }, columnTypes: { day: "date" } }
  ```
  
  - **Texts that are numbers or dates:** `columnTypes` of the data or the `DataSource` names their columns, as `"number"` or `"date"`. A column of numbers doesn't need it. Any other word is refused with a message.
  - **The simple columns of the framework adapters** keep `type`, as `"number"`, `"date"` or `"text"`. Use `"number"` with a `numberFormat` instead of `"currency"`, and leave `"general"` out.
  - **`parseCellEntry(text, numberFormat, locale)`** no longer takes a type, and `getCellInput()` returns the cell's `numberFormat` in place of `format`.
  - **`store.loadPage(sheet, page, protect, columnTypes)`** takes the page as one value, `{ start, columns, rows }`, the same one a `DataSource` returns.
  - **On a phone,** the editor always opens the full keyboard, since any cell can take a formula. It showed the number pad in `number` and `currency` columns.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - CSV and TSV files open as workbooks and are written as streams, through the engine:
  
  - `openCsv(source, options?)` reads a file, bytes, a stream or text into a new workbook with one sheet, which `await createGrid(container, { workbook })` shows. It finds the delimiter (comma, semicolon, tab, pipe or a `sep=` line) and the encoding (UTF-8, UTF-16 or Windows-1252), and gives each column its type. Identifiers such as `00123` and numbers of 16 digits or more stay text, and so does `3,14159` in a file read as `en-US`; `fieldConversion: "likeExcel"` reads a file as Excel opens it.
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
  - A file past a limit fails with a `SheetwriteError` whose `code` is `resource-limit`; `context` names the limit and the cell. The error codes that start with `delimited-` are gone.

- [#2467](https://github.com/chh-ay/sheetwrite/pull/2467) [`c4ce200`](https://github.com/chh-ay/sheetwrite/commit/c4ce2005fb2ffd00490764c450c94503814feb3f) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine reads the rows of the tables that only Excel's data model holds, straight from the model's part of the file. A damaged table costs only itself, and `store.getStoredTableStatus(id)` says why; before, one damaged table left all of them without rows. A damaged file that claims billions of rows is refused before memory is reserved for them.
  
  **Values of large tables are no longer lost.** In a table that only the data model holds, some values could be read as blank, from about 50,000 rows on. Totals were wrong, and Excel couldn't read the data model of a file that was then saved. Now every value is read, and a part that can't be read is an error, never a blank.
  
  **Columns of Excel's type Currency have their real values.** In a table that only the data model holds, they were read 10,000 times too large: 1.2345 became 12,345, every total over them was wrong, and a saved file could get the wrong numbers. A saved file also keeps the type Currency. Tables whose column got another type in Excel after it was loaded, which were left out with a message, are read now.
  
  Such a workbook, once it's saved and opened again, no longer needs the XLSX add-on for these rows, and `@sheetwrite/xlsx` starts no worker for them.
  
  **Breaking:** nothing has to be written instead, because the engine does the work itself. These are gone:
  
  - from `@sheetwrite/core`: the add-on part `modelStore` and the types `XlsxModelStoreReader`, `DecodedStoredTable`, `DecodedStoredColumn` and `StoredColumnValues`
  - from `@sheetwrite/wasm`: `setStoredTable`, `setStoredTextColumn`, `setStoredNumberColumn`, `setStoredArithmeticColumn` and `setRelationships`; `checkRelationship` replaces `relationshipStatus` and `relationshipKeyStatus`

- [#2161](https://github.com/chh-ay/sheetwrite/pull/2161) [`d844ff5`](https://github.com/chh-ay/sheetwrite/commit/d844ff5d8cceafc5636c0b1a7bf02bff04802837) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid asks again for rows whose `getRows` request failed: after 1, 2, 4, 8 and 16 seconds, as long as it still needs them. Before, rows could stay empty after a short outage until something repainted the grid, and a failing server got new requests on every repaint, such as each move of the selection.
  
  - `datasource-error` has a new field `retryInMs`: the pause before the next try, or `null` when the grid does not ask again by itself. The event fires for each failed try.
  - `grid.refresh()` asks at once for all failed rows, for example from a "Try again" button.
  - An error with `retryable: false` is never tried again. Set `retry: false` on the datasource when `getRows` has its own retries.
  - `loading-change` keeps `waiting: true` while a next try is planned.
  - The new exported type `DataSourceErrorEvent` describes the event.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - The date picker can show week numbers: `datePicker: { weekNumbers: "iso" }`, or `"locale"` for the way the column's locale counts. They are off by default.
  
  The framework components compare the settings of `datePicker` and `rowSelection` by their fields. Settings written inline, such as `rowSelection={{ selectAll: "all" }}`, made a new grid on every render before.

- [#2230](https://github.com/chh-ay/sheetwrite/pull/2230) [`0358ba6`](https://github.com/chh-ay/sheetwrite/commit/0358ba65db51f2b4e588a0c76771de9380bd8ebc) Thanks [@chh-ay](https://github.com/chh-ay)! - Rows and columns can be dragged to another place. Select whole rows or columns and drag the six dots on their header; a line shows where they land, and the drop is one undo step. The cell menu has Move Up, Move Down, Move Left and Move Right for the same, and Alt+Shift+Up and Alt+Shift+Down move rows. In code, call `grid.actions.moveRowUp()`, `moveRowDown()`, `moveColumnLeft()` or `moveColumnRight()`.

- [#2460](https://github.com/chh-ay/sheetwrite/pull/2460) [`3b6393b`](https://github.com/chh-ay/sheetwrite/commit/3b6393b0e14c728b9088e5f7b894b2119a3524f1) Thanks [@chh-ay](https://github.com/chh-ay)! - With rows from a data source, a cell can't be opened for editing before its value has arrived. Before, F2 and Enter on such a cell could empty it or store `#GETTING_DATA` in the place of its value.
  
  - F2, a double click and your own cell editors wait for the value: a message beside the cell says that it is still loading. You can still type a new value over the cell, and store it once the value is there.
  - The formula bar stays empty and locked until the value is there. If you built your own, lock it while the new `CellInputSnapshot.isLoading` is `true`.
  - `toXlsxTable` and `toXlsxTableStream` reject with `incomplete-data` while rows of a paged sheet are missing, as `exportCsv` does. Before, the file had `#GETTING_DATA` in their place.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - - **Undo after someone else moved, inserted or deleted lines:** undoing your own moved rows, columns or cells could move the wrong ones and write over others without a message. Each step now follows the other person's edits. Where no exact place is left, for example because both moved the same rows, that step and the ones before it are given up, and the message says so.
  - **Inserting cells above the sheet's last row** could push a name, note, rule or format past it, and the document could no longer be saved. As in Excel, a range now ends at the sheet's edge, a name that is pushed off reads `#REF!`, and a rule or format goes. A note, link or merged cell that would leave the sheet refuses the edit. The same goes for the last column.
  - **Changed result: a range whose edge is a moved row or column.** When row 4 moves below row 6, `=SUM(A1:A4)` now becomes `=SUM(A1:A6)`, as in Excel; before, it became `=SUM(A1:A3)`. Formulas, names, print areas and chart series follow this rule.

- [#2119](https://github.com/chh-ay/sheetwrite/pull/2119) [`e516cab`](https://github.com/chh-ay/sheetwrite/commit/e516cab917b2eeeacf1aa743e94d8d7e7047e62d) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo no longer replaces your server's values with blanks. An edit over cells
  that `getRows` had not delivered yet was accepted, and undoing it wrote a blank,
  or the text `#GETTING_DATA`, into those cells and sent it on. The grid now
  refuses such an edit and says why beside the cell: typing, pasting, filling,
  clearing, formatting, merging, moving and sorting, in dense and paged storage.
  Sorting a range with `permuteRows` in a paged sheet no longer blanks rows that
  are not loaded, and copying a cell that is still loading no longer puts
  `#GETTING_DATA` on the clipboard.
  
  Undo of an edit over a typed error value, such as `#N/A`, brings back the error
  instead of its text, so `ISNA` of the cell is true again.
  
  Deleting a sheet whose cells are not all loaded clears the undo history, as
  deleting a sheet does in Excel.
  
  **Breaking:**
  
  - Before: `applyTransaction` answered `{ status: "noop", reason: "incomplete-data" }`.
    After: `{ status: "rejected", issues: [{ kind: "incomplete-data", ranges, message, … }] }`.
    Load `ranges`, then apply the transaction again.
  - `CellChange.oldValue` is `null` for a cell that was not loaded before the change.
  - `store.canApplyLocally` is gone; apply the transaction and read its result.
  - `store.captureRangeHistory` throws `IncompleteDataError` when the range holds
    cells that are not loaded.

- [#2291](https://github.com/chh-ay/sheetwrite/pull/2291) [`54c03cc`](https://github.com/chh-ay/sheetwrite/commit/54c03cc8c8059c05abf16b54cbc6dc81d404d892) Thanks [@chh-ay](https://github.com/chh-ay)! - **Upgrading? Add one line to pages that start with a sheet.** The engine is larger than in 0.8.1. Without the line, the first visit shows its values about 0.2 seconds later than with 0.8.1; with it, about 0.1 seconds sooner (measured on "Fast 4G" with a slow processor). The line lets the engine download beside your JavaScript instead of after it. With Vite, also for React, Vue and Svelte, it is the new plugin:
  
  ```ts
  import { sheetwrite } from "@sheetwrite/core/vite";
  
  export default defineConfig({ plugins: [sheetwrite()] });
  ```
  
  In Next.js, put the script into the page:
  
  ```tsx
  import { engineDownloadScript } from "@sheetwrite/core/engine-download";
  
  const engine = new URL("@sheetwrite/wasm/engine.wasm", import.meta.url);
  
  <script dangerouslySetInnerHTML={{ __html: engineDownloadScript(engine) }} />;
  ```
  
  For webpack, Bun, esbuild and other setups, the docs have the line to copy. All of them work with a strict Content Security Policy. In development, a page that could use this says so once in the console. See [Make the first load faster](https://www.sheetwrite.dev/docs/start/first-load/).

- [#2399](https://github.com/chh-ay/sheetwrite/pull/2399) [`a70e242`](https://github.com/chh-ay/sheetwrite/commit/a70e242f48702a657085d67d8c4bad657253f570) Thanks [@chh-ay](https://github.com/chh-ay)! - `engineMemoryBytes()` gives the memory that the engine has reserved, in bytes. All grids of a page share it. It isn't the size of a workbook, and it never falls by itself, only after `releaseEngineMemory()`.
  
  **Breaking:** the report that split this memory into 18 parts is gone: `grid.getRuntimeResourceSnapshot()`, the store's method of the same name, `resetRuntimeResourceAccounting()` and `withResourceOperation()`.
  
  ```ts
  // Before
  const report = await grid.getRuntimeResourceSnapshot("scroll", "settled");
  const bytes = report.wasm.wasmCommittedBytes;
  
  // After
  import { engineMemoryBytes } from "@sheetwrite/core";
  const bytes = engineMemoryBytes();
  ```
  
  What else was in the report:
  
  - **The browser's own figures** (`report.runtime`): read `performance.memory`, or `process.memoryUsage()` in Node and Bun.
  - **The pages that a data source keeps:** `store.getPagedStats(sheet)`, as before.
  - **The size of each part, the texts and tiles that a grid caches, and the counts of calls into the engine:** gone, without a replacement.
  
  These exports of `@sheetwrite/core` go with it: `assertRuntimeResourceSnapshot`, `createRuntimeResourceSnapshot`, `decodeStoreMemoryStats`, `diffRuntimeResourcePhases`, `emptyStoreMemoryStats`, `observeRuntimeMemory`, `RUNTIME_RESOURCE_SCHEMA_VERSION`, `STORE_MEMORY_HASH_ESTIMATE_VERSION`, `STORE_MEMORY_PROTOCOL_VERSION`, `WASM_MEMORY_OWNERS` and their types. `VisibleWindowView` loses `ffiBoundaryCalls`, `ffiInputBytes` and `ffiLargestTransferBytes`, and `SheetwriteErrorOperation` loses `"resource-diagnostics"`. In `@sheetwrite/wasm`, `CellStore` loses `memoryStats()` and `wasmCommittedBytes()`; read `getMemory().buffer.byteLength`.

- [#2222](https://github.com/chh-ay/sheetwrite/pull/2222) [`fb4b415`](https://github.com/chh-ay/sheetwrite/commit/fb4b415484dd3ed4bbecdb969e6f7f3ff15a126b) Thanks [@chh-ay](https://github.com/chh-ay)! - More everyday formulas give Excel's result:
  
  - `COUNT` counts numbers typed as text and logical values in the call: `=COUNT("5",TRUE)` is 2.
  - `TIME` and `DATE` take negative parts, and `HOUR`, `MINUTE` and `SECOND` round to the nearest second.
  - `XLOOKUP` and `XMATCH` take match mode 3, a regular expression. `MATCH` reads only the sign of its match type, and modes given as a fraction round down.
  - `LAMBDA` takes optional parameters in brackets: `=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(1)`. XLSX files keep them.
  - `TEXTJOIN` takes turns with several delimiters, `REGEXEXTRACT` puts all matches in one row instead of a column, and `INDEX` gives a whole row of a calculated table with one index.
  - `LARGE` and `AGGREGATE` 14 round a fraction up. The field number of `DSUM` and its relatives can be a fraction or `TRUE`.
  - `FREQUENCY` ignores bins that are no numbers, `XIRR` takes dates before the first one, and `FACTDOUBLE(-1)` is 1.
  - `NEGBINOM.DIST` with a probability of 0 or 1 is `#NUM!`, `SUMX2MY2` and its relatives without a pair of numbers are `#DIV/0!`, `SHEETS` of a value is `#N/A`, `BYROW` without a `LAMBDA` is `#CALC!`, and `TYPE` of a `LAMBDA` is 128.

- [#2405](https://github.com/chh-ay/sheetwrite/pull/2405) [`f21ddc1`](https://github.com/chh-ay/sheetwrite/commit/f21ddc19f2a0c4a3d12584f777fb9fb6ea19a334) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving a workbook keeps Excel's data model as Excel wrote it until somebody changes the data model itself. Before, a note, a wider column or a changed number on a sheet with one of its tables removed the data model from the saved file, and a table that was added to the data model without a query lost it with every save.
  
  The data model also stays when a table that it loaded is renamed or deleted, or its sheet is, as in Excel: the model keeps the rows, and pivots and measures go on reading them. Workbooks in which Excel did this open with the table, its relationships and its measures. Pivots over the data model stay pivots, too, and refresh from Excel's own model, with the names that their summaries have there. Moving, renaming, restyling or removing such a pivot, or inserting a row above it, leaves the data model alone; only a pivot that needs a new column or summary changes it. Without a data model, the saved file has no connection to one any more; Excel refused such files. Whenever the saved file doesn't have Excel's data model as Excel wrote it, for example after a new measure, the warning says so in a plain sentence with `lost`, and `Grid.confirmXlsxExport` asks before the file is written. Such a warning also arrives when there are more than 64 others. The same holds for a table that Excel can't refresh from its query any more, and for a pivot over the data model that can only be saved as cells.
  
  A data model over 64 MB stays in the grid and in the saved file, if you raised `maxPreservedBytes` to open it. Before, the grid dropped it, and the save named a wrong reason.
  
  A measure with two minus signs in a row, such as `=SUM(Orders[Amount])--1`, isn't written to Excel's data model any more: Excel reads everything after them as a comment, and the result was wrong. A warning names the measure.
  
  **Breaking:** `XlsxSourceDataModel` no longer has `sheets`, because changed cells don't matter any more, and it has `pivots`, the PivotTables over the data model that the opened file held, and `needs`, the columns and summaries that they needed. `XlsxSourceDefinedName` and `XlsxSourceModelTable` have the optional `worksheetTable`, the worksheet table that a hidden name or a table of the model stands for, and `XlsxSourceModelTable` also its name at import, `worksheetTableName`.

- [#2140](https://github.com/chh-ay/sheetwrite/pull/2140) [`e08690a`](https://github.com/chh-ay/sheetwrite/commit/e08690a22923d31b7c2b4acbdd1bcb1cddb85cc0) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar has Excel's Cancel, Enter and Insert Function buttons. Cancel drops the edit and Enter stores it without leaving the cell, for an edit in the cell or in the bar, so a phone without an Escape key can cancel an edit. Insert Function starts a formula and lists the functions. The name box has an arrow that lists the workbook's names and tables and goes to the one you choose.
  
  The arrow at the end of the bar, or Ctrl+Shift+U, expands it to several lines, so a long formula shows whole. The function list always shows whole rows, and on a phone it no longer repeats the highlighted function's description above the list.
  
  Pressing the Enter key in the formula bar now moves to the next cell, as in Excel; it stayed on the cell before.
  
  The name box now has the role `combobox`, because it has a list. If your tests find it with `getByRole("textbox")`, look for `"combobox"` instead.
  
  If you place the row yourself with `createNameBox` and `createFormulaBar`, the buttons and the arrow come with them; remove your own "fx" label. The text fields are now `piece.field`, and `piece.element` is the box around the field and its buttons:
  
  ```ts
  const formulaBar = createFormulaBar(row, grid);
  formulaBar.field.placeholder = "Select a cell"; // was formulaBar.element
  ```

- [#2217](https://github.com/chh-ay/sheetwrite/pull/2217) [`c837dfc`](https://github.com/chh-ay/sheetwrite/commit/c837dfcbe83e7e58eaeecf6961b0c38d3f96d853) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid shows numbers and dates with the same rules as `TEXT`, Find and CSV files, and more number formats look as they do in Excel:
  
  - A format without a digit before the point shows the whole part: 2.5 in `.0` is `2.5`. It was `.5`.
  - Excel's Long Date shows `January 1`, not `January 01`. `[$-F800]` and `[$-F400]` show the long date and the long time of the column's `numberLocale`.
  - With three sections and a condition in the first, the second takes the negative numbers and the third the rest.
  - A General number in a narrow column shortens as in Excel, which counts characters instead of measuring them. A small number shows in full when it fits: `0.00001`.
  - A percentage such as `1999%` reads as 19.99 exactly, in cells of a CSV file, in `VALUE` and in conditions.
  - A new number format or `numberLocale` of a column shows at once, not only after the next change of the layout.
  
  **Breaking:** `formatNumber`, and `renderChartSvg` of `@sheetwrite/charts/svg`, need a loaded engine. Call `await initSheetwrite()` once before you use them; until then they throw an error that says so. The React, Vue and Svelte components load the engine when they mount.
  
  ```ts
  import { renderChartSvg } from "@sheetwrite/charts/svg";
  import { formatNumber, initSheetwrite } from "@sheetwrite/core";
  
  await initSheetwrite(); // new: once, before the first call
  formatNumber(1234.5, "#,##0.00");
  renderChartSvg(view, { width: 320, height: 200 });
  ```
  
  **Breaking:** `¤` in a number format shows as `¤`, as in Excel. It showed `$`. Write the currency sign you want, such as `[$€-407]`.

- [#2400](https://github.com/chh-ay/sheetwrite/pull/2400) [`d80761c`](https://github.com/chh-ay/sheetwrite/commit/d80761cb3308406486de74d40bdc1027286f6fcf) Thanks [@chh-ay](https://github.com/chh-ay)! - When the engine stops after an internal mistake, an editable grid now starts a new one and goes on. Every finished change is there, saved or not, and a message shows the one that isn't, with a button to copy its text. Undo starts anew. Before, the grid could look alive while it took no more edits, and everything since the last save was lost.
  
  - `engine-failed` also tells which change was being made (`change`). After `preventDefault()` the grid doesn't restart and shows no message.
  - `engine-restarted` is new and comes after every restart. Its `notMade` gives the finished changes that the new workbook doesn't have, when one of them can't be made again.
  - An editable grid loads `families/memory.wasm` about a second after its start. If your app serves the engine's files by name, serve this one too.
  - `isSheetwriteReady()` stays `true` after a stop, and you can make a new grid or store at once, without another `initSheetwrite()`.
  - If your app destroys the grid and creates another one in `engine-failed`, call `event.preventDefault()` there.

- [#2164](https://github.com/chh-ay/sheetwrite/pull/2164) [`abab42b`](https://github.com/chh-ay/sheetwrite/commit/abab42b4558b9083e032dd581a3b63b16b71660a) Thanks [@chh-ay](https://github.com/chh-ay)! - Growing a sheet at its end no longer changes formulas. `=SUM(A1:A100)` on a sheet of 30 rows became `=SUM(A1:A110)` when a paste, a pivot table, a query or `insertRows(30, 10)` added 10 rows below the last one; it now stays as written, also after undo and after restoring an older version.
  
  The operations `addRows`, `removeRows`, `addColumns` and `removeColumns` have a new option `atEnd: true` for this. Without it, references follow as before. With it:
  
  - An operation that isn't at the sheet's end is refused.
  - Rows or columns that hold data aren't taken away. So undoing "add rows" is refused, with the address of the cell, while someone else's data is in the last rows. Before, that data was deleted.
  
  `@sheetwrite/wasm` has `resizeRows` and `resizeColumns`.

- [#2246](https://github.com/chh-ay/sheetwrite/pull/2246) [`a3d3022`](https://github.com/chh-ay/sheetwrite/commit/a3d3022728eb372b715e8155d282ccf9e1d27f84) Thanks [@chh-ay](https://github.com/chh-ay)! - Texts in your data (`data`, or the pages of a data source) are read by the engine, with the rules of typed CSV columns. An amount such as `59,00` no longer turns into 5,900.
  
  In a `number`, `currency` or `date` column:
  
  | Text | Column | Before | Now |
  |---|---|---|---|
  | `59,00` | `currency` | 5,900 | text |
  | `£5` | `currency` | 5 | text |
  | `25/12/2026` | `date` | 25 December 2026 | text |
  | `1899-04-28` | `date` | -247 | text, as Excel has no dates before 1900 |
  | `1,234.50` | `number` | text | 1,234.5 |
  | `12%` | `number` | text | 0.12 |
  | `0x10` | `number` | 16 | text |
  
  Texts are read as US English, whatever the column's `numberLocale`, because data from a server doesn't change with the reader. Pass numbers, `1234.5`, `2026-12-25` or `2026-12-25T09:30:00`; these read as before. An amount with a currency sign, commas or parentheses keeps 15 digits, as Excel does; a plain number keeps all.
  
  A text that doesn't fit its column stays text and is reported once for the column, with an example and the cells: in the new grid event `data-problem` (`onDataProblem` in React and Svelte, `data-problem` in Vue), in the new store option `onDataProblem`, and as a console warning.
  
  - AutoComplete also completes a text such as `£5`, which is now a text.
  - The Data Validation dialog takes the numbers, dates and times that a cell takes, such as `10%` or `15-Jan-2026`.
  - A cell typed as ` '59` keeps its apostrophe, as in Excel.
  
  **Breaking:** `parseDateInput` is gone. Use the reader that cells use, after `await initSheetwrite()`:
  
  ```ts
  // before
  const serial = parseDateInput("2026-05-04");
  
  // after
  const { value } = parseCellEntry("2026-05-04", "date");
  ```

- [#2222](https://github.com/chh-ay/sheetwrite/pull/2222) [`fb4b415`](https://github.com/chh-ay/sheetwrite/commit/fb4b415484dd3ed4bbecdb969e6f7f3ff15a126b) Thanks [@chh-ay](https://github.com/chh-ay)! - Your own functions work on a site whose Content Security Policy allows `connect-src 'self'` only. The engine code that registers them was a small module of its own. Vite could put it into the JavaScript as a `data:` URL, which such a policy blocks, and `initSheetwrite` failed. It is now part of the main module.
  
  **Breaking:** the engine family `functions` is gone. If your add-on lists it, remove it: `engineFamilies: ["functions"]` becomes no `engineFamilies` at all. Apps that use `functionsAddon` change nothing. An unknown family name now gives an error that names it.

- [#2214](https://github.com/chh-ay/sheetwrite/pull/2214) [`d4ab4ed`](https://github.com/chh-ay/sheetwrite/commit/d4ab4ed30996b361d33e6a3186965e1b003d1de1) Thanks [@chh-ay](https://github.com/chh-ay)! - **File › Import CSV** opens a CSV, TSV or text file in the grid. A window shows the first rows with each column's type and lets the user correct the encoding, the delimiter, the type detection and the language of the numbers and dates. `grid.actions.importCsv()` and the toolbar action `importCsv` run the same command.
  
  - Import CSV and Import XLSX ask before a file replaces a workbook that holds something, and offer to export it first. Import XLSX replaced it without a question.
  - `openCsv(source, { rowsPastLimit: "leaveOut" })` opens the first rows of a file with more rows than `limits.maxRows`, and reports a problem `rows-left-out`.
  - A file with zero bytes reports a problem `binary-data`: it is probably no text file.
  - When a file passes `limits.maxCells`, the error's `context` says in `rowsThatFit` how many of its first rows can be opened.
  - The ribbon's **File** tab now shows without the XLSX add-on too.

- [#2214](https://github.com/chh-ay/sheetwrite/pull/2214) [`d4ab4ed`](https://github.com/chh-ay/sheetwrite/commit/d4ab4ed30996b361d33e6a3186965e1b003d1de1) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.importWorkbook` keeps the grid's custom functions. After an import, every formula that called one showed `#NAME?`, in the imported workbook and in new cells.
  
  It also takes a filled `SheetwriteStore`, so a CSV file opens in a grid that is already on the page: `grid.importWorkbook(async (signal) => (await openCsv(file, { signal })).workbook)`. The store belongs to the grid from then on. An import that is refused reports the operation `workbook-import` instead of `xlsx-import`.
  
  Dialogs open centred in the window, and large ones no longer reach past the edge of a phone's screen.

- [#2168](https://github.com/chh-ay/sheetwrite/pull/2168) [`eea6b74`](https://github.com/chh-ay/sheetwrite/commit/eea6b744051cbbcccd89808ae4a31961f0db1419) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert Function asks for a function and then for its arguments, as Excel's two dialogs do. The _fx_ button, the ribbon's Formulas tab, Shift+F3 and `grid.actions.insertFunction()` open it.
  
  - The dialog finds a function by its name, by what it does ("rounds a number") or by category, and lists your custom functions too.
  - **Function Arguments** is a side panel, so the sheet stays usable: click or drag over cells to fill the argument you are in. It shows each argument's value and the formula's result. On a phone, **Select cells** uncovers the sheet.
  
  Every built-in function now has a sentence that says what it does. Formula help, Explain Formula and `listFunctions` showed only its group before ("Math and trigonometry function."); the group is in the new `category` field of `FormulaFunctionMetadata`, which custom functions can set as well.
  
  Formulas › Insert Function was a menu of custom functions, shown only in a grid that has some. It is now always there and opens the dialog.

- [#2290](https://github.com/chh-ay/sheetwrite/pull/2290) [`764e594`](https://github.com/chh-ay/sheetwrite/commit/764e5943c4575830ffc96d07efc402f53344f2b5) Thanks [@chh-ay](https://github.com/chh-ay)! - **Workbooks with many large, mostly empty sheets open now, and take far less memory.** Until now empty cells counted toward the size limit, so 50 sheets with only a few filled cells each could be refused.
  
  **Breaking:** one limit replaces three. `maxFilledCells` (25,000,000 by default and at most) counts the cells of the whole workbook that have content or a format of their own. `maxDenseCells`, `maxLocalPagedCells` and `maxLogicalCellsPerSheet` are gone from `SnapshotResourceLimits`.
  
  - If you lowered `maxDenseCells` or `maxLocalPagedCells` to bound memory for untrusted files, set `maxFilledCells` instead.
  - An edit that would fill too many cells is rejected with a `resource-limit` issue whose resource is `filled-cells`. It replaces `sheet-cells` and `local-paged-cells`.
  - Another user's edit is never refused for this limit.
  - In `@sheetwrite/wasm`, `CellStore.setStorageLimits` and `isLocalPaged` are gone. The engine chooses how it stores a sheet, and `storedCells()` counts the filled cells.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - Functions that load on demand cope better with a bad connection.
  
  - Each engine family installs as soon as it arrives. One that fails or is slow no longer keeps the others' formulas at `#GETTING_DATA`.
  - A family that fails is tried again after 1, 2, 4 and 8 seconds, then when the browser is back online and at the next edit. Before, each painted frame could ask for it again.
  - The new grid event `engine-family-error` tells your app once per outage, with the families and the cause. The waiting cells then show the text `#GETTING_DATA` instead of the loading bar.
  - In `@sheetwrite/wasm`, `families.loadPending` takes `{ names, retry }`, and `families.onFailure` and `families.hasFailed` are new.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - The name box has Excel's three dots after it, which change its width by dragging or with the arrow keys. The width stays until the page closes. A touch screen has no dots.
  
  The dots sit in the gap between the name box and the next element of its row. If you place the two pieces yourself, leave at least 8 px between them, and count one more Tab stop after the name box.

- [#2196](https://github.com/chh-ay/sheetwrite/pull/2196) [`7162df6`](https://github.com/chh-ay/sheetwrite/commit/7162df6808ef0ccb415a87eeed1b754627d3f175) Thanks [@chh-ay](https://github.com/chh-ay)! - Notes, links, merged cells and protected ranges always follow their cells, and undo puts them back exactly, also after someone else has inserted, deleted or moved rows and columns. Before, undoing a deleted note could put it on another row.
  
  **What you have to change:**
  
  - `ProtectedRange` and `CellHyperlink` have `ranges`, a list, in place of `range`. Write `ranges: [range]`. When a part of a link's cells moves away, or a row out of the middle of a protected range, it stays one link or range with several areas.
  - `CellHyperlink` has no `style`. Format the cells of the link instead; without a format of their own they look like a link, as before.
  - The target of a link keeps its address when rows, columns or cells are inserted, deleted or moved, as in Excel. It used to follow its cells. The link itself still moves with its own cell. A link whose target ends up past the sheet's last row or column stays, but can't be followed.
  - A link to a sheet that is removed stays, with `target: { kind: "broken" }`. It used to disappear.
  - Lists of links and protected ranges are in the order of their IDs.
  
  A merge that loses all its cells but one goes away, as in Excel.
  
  **Old workbooks still open when they have more than today's limits allow.** This is what happens to it:
  
  - **Left out, because it shows nothing:** a merge of one cell, and an empty note.
  - **Kept as it is:** a sheet name that Excel wouldn't take, a sheet id of any length, a note of more than 32,767 characters, and a label or `permissionKey` of more than 255 characters or with a line break. Only a new edit with such a text is refused.
  - **Changed:** half of a character, such as a cut-off emoji, becomes `�`. A link or protected range with one `range` gets `ranges`, and a link loses its own `style`: it looks like a link again, unless its cells have a format.
  - **In an XLSX file:** a note that is too long is cut, with a warning. A sheet name that Excel wouldn't take still stops the export, and the error names the sheet.

- [#2303](https://github.com/chh-ay/sheetwrite/pull/2303) [`6611e20`](https://github.com/chh-ay/sheetwrite/commit/6611e20c912951da6021b08b6c11d0cbd11ca65e) Thanks [@chh-ay](https://github.com/chh-ay)! - A number shows the same text everywhere. `getCellText`, Find, filter lists, the CSV export with `content: "displayText"` and Excel's filter lists in XLSX files skipped a number format in a column's `cellStyle`: with `cellStyle: { numberFormat: "0%" }`, the grid painted `50%` and `getCellText` gave `0.5`. Dragging a date down counts the days when only its column has the date format. Format Cells opens with the fonts, fills and alignment that a cell has from its column, and Recommended PivotTables knows a column as dates by its number format.
  
  **Breaking:** a column's number format has one place, `numberFormat`. Its `cellStyle` can't hold one any more. Saved workbooks and saved edits are converted when they're read.
  
  ```ts
  // Before
  { key: "share", header: "Share", width: 80, type: "number", cellStyle: { numberFormat: "0%", bold: true } }
  // After
  { key: "share", header: "Share", width: 80, numberFormat: "0%", cellStyle: { font: { bold: true } } }
  ```

- [#2442](https://github.com/chh-ay/sheetwrite/pull/2442) [`1c3d822`](https://github.com/chh-ay/sheetwrite/commit/1c3d822d0307c6803cdd05130ca3df2704d6e108) Thanks [@chh-ay](https://github.com/chh-ay)! - A protected range stays whole when single cells move. A cut, or cells inserted or deleted with the others shifted, takes a protected range along only when all of it moves. Otherwise the range stays where it is:
  
  - **Cells cut out of it** are open at their new place, and the old place stays protected.
  - **Cells pasted into it** by a cut are protected there. Undoing that cut needs the permission for the range.
  - **Cells inserted or deleted above it** in only some of its columns no longer shift its protection in those columns.
  
  Inserted, deleted and moved rows and columns still take the protection of their cells along.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - When two spilled arrays want the same cell, the one that held it first keeps it, as in Excel, and the workbook remembers that. Before, the winner depended on what your copy had calculated last. With `=SEQUENCE(1,3)` in A8 and then `=SEQUENCE(3)` in B6, a saved workbook could open with other values than it was saved with, and two people could see different ones.
  
  - Undo and redo bring the earlier array back, and inserted, deleted, sorted and moved cells take the choice along.
  - XLSX files keep it too, in the range that Excel saves with each array.
  - Someone's Delete no longer gets lost when another person's array has meanwhile spilled into the deleted cells. Before, sync refused it, and the workbook had to be reloaded without the unsent edits.
  - The sheet has the new list `spillHolders`, and the document the new operation `setSpillHolders`. An edit adds the operation by itself where it is needed, so a host only has to store and forward it like the others. A transaction can therefore hold one operation more per sheet than the edit you sent, which matters if your server sets its own limit.
  
  **Upgrade:** a workbook saved before has no such list. If two arrays in it want the same cell, the formula that comes first in the sheet, row by row, gets it. Everyone who edits a document together needs this version, because an older one refuses the new operation.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotCharts made in Excel open as charts over their pivot. They follow the pivot's filters, sorting and source, can be edited, keep Excel's colors and combo types, and export as PivotCharts again. A chart can show a pivot on any sheet, not only its own (`ChartDefinition.pivot`), and the new `pivotSeries` gives single series of such a chart their own format, which stays with its item. Exporting a snapshot with a chart over a pivot now writes the chart's values; before, only an export from a grid or a store did.

- [#2425](https://github.com/chh-ay/sheetwrite/pull/2425) [`e04a9d2`](https://github.com/chh-ay/sheetwrite/commit/e04a9d21121aa443b9d5ef937efd570c4ec6093f) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot's filter at "(All)" counts every row, also those with a new item. Before, it was a list of the items of that moment: a new product was left out of the totals, and the filter showed "(Multiple Items)", though nobody had changed it ([#2417](https://github.com/chh-ay/sheetwrite/issues/2417)).
  
  - **With some items unticked, a new item stays out, as in Excel.** If an XLSX file has "Include new items in manual filter" switched on, new items count. Before, that setting was ignored, and lost when the file was saved. It works the same for report filters, row and column fields, and slicers.
  - **A single chosen item stays chosen** when the source has no other item. The filter showed "(All)" then, and `GETPIVOTDATA` gave `#REF!` for the item; now it gives its value.
  - **A field with more than 10,000 items can stand in the Filters area.** If somebody unticks an item of such a field, the grid says that this isn't possible. Before, all items after the first 10,000 dropped out of the totals.
  - **Files saved with an earlier version** can hold a list that once was "(All)", if a new item came before the file was saved. Nobody can tell these apart from a real choice, so such a filter keeps its items. Tick "(Select All)" in it once. A filter or slicer that kept no item at all shows all items now, with a warning, because Excel has no such filter.
  
  **Breaking:** a filter lists its items in `only` or `allBut`, no longer in `values`. `setSlicerSelection` takes the same, and refuses a plain list.
  
  ```ts
  // Before
  filters: [{ field: 2, values: ["Desk", "Chair"] }];
  grid.setSlicerSelection("region-slicer", ["East"]);
  
  // After
  filters: [{ field: 2, only: ["Desk", "Chair"] }]; // these two, and no new item
  filters: [{ field: 2, allBut: ["Lamp"] }]; // all but this one, new items too
  filters: [{ field: 2 }]; // "(All)"
  grid.setSlicerSelection("region-slicer", { only: ["East"] });
  ```

- [#2169](https://github.com/chh-ay/sheetwrite/pull/2169) [`d629143`](https://github.com/chh-ay/sheetwrite/commit/d629143a4d6cc3dbcf7db18e5ed99caa1744a73d) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot table with a report filter and no row field no longer stops the engine. That also happened when the source column of the only row field was deleted. Pivots without a row field have Excel's layout: with a column field and one value, the value's name is beside the numbers and the last column is "Grand Total"; with only a column field, the item names show without an empty row below. `getPivotResult` also returns `reportCols`, the columns of the report below its filter rows, because those rows can be wider.

- [#2113](https://github.com/chh-ay/sheetwrite/pull/2113) [`5767541`](https://github.com/chh-ay/sheetwrite/commit/57675417c60e8ba3df2531486d5ac18f3520897f) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import no longer drops part of a query. A replacement value, culture, sort order, column list or any other argument that a saved query cannot hold now keeps the query as text and names the function in `unsupported`. Before, the query was imported without it and could give other rows than Excel.
  
  More queries import: two columns that swap names, a join after a rename, a group total named after a renamed column, a filter on a logical column (`each [Paid]`), and joins to queries with names such as `type` or `[#1](https://github.com/chh-ay/sheetwrite/issues/1) rates`.
  
  - `PowerQueryImport` has a new `losses` list. It names imported queries that refresh differently in Sheetwrite than in Excel, for example a whole-number column, which Excel rounds. XLSX import reports each as a `query-loss` warning. A custom Power Query codec may leave the list out.
  - Query filters have a new predicate, `{ kind: "isTrue", column }`, written `Paid is true` in the query panel.
  - CSV and JSON sources may start with a byte order mark, which Excel's "CSV UTF-8" format writes.
  - Semi and anti joins export as `Table.NestedJoin`, so Excel returns only the columns of the kept side.
  
  Two results change to match Excel:
  
  - `onError: "null"` also turns errors that the column already had into null.
  - Mixed values in keys, `min` and `max` order as dates, date/times, numbers, logicals, then texts.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - 21 functions that few workbooks use now load the first time a formula calls one, so that pages without them don't download them. They join the engine families that hold the functions of their area:
  
  - `finance`: `PV`, `FV`, `PMT`, `IPMT`, `PPMT`, `NPV`, `IRR` and `RATE`
  - `text`: `PROPER`, `REPT`, `CLEAN`, `CHAR`, `CODE`, `UNICHAR`, `UNICODE` and `NUMBERVALUE`
  - `dates`: `WEEKNUM`, `WORKDAY`, `NETWORKDAYS`, `YEARFRAC` and `DAYS360`
  
  Until its family arrives, such a formula shows `#GETTING_DATA`, as other functions on demand do. To have them from the start, name the families: `await createGrid(host, { workbook, engine: { preload: ["finance", "text", "dates"] } })`.
  
  Conditional formatting rules, data validation rules and the preview of a formula now ask for the code their functions need. Before, a validation rule let the first entry pass while its function was loading, a color rule waited for the next edit, and a preview kept showing that it was loading.

- [#2470](https://github.com/chh-ay/sheetwrite/pull/2470) [`6bb0ff5`](https://github.com/chh-ay/sheetwrite/commit/6bb0ff50a5f5b2bce72927238a851e8c6fe2bc28) Thanks [@chh-ay](https://github.com/chh-ay)! - More numbers are Excel's:
  
  - **`XIRR` and `IRR` with several right rates,** which happens when money is paid again after some has come back, give the rate that Excel gives. `=XIRR({-100,250,-140},{45000,45365,45730})` was -15% and is 65%. `=IRR({-100,230,-132},0.15)` was 10% and is 20%.
  - **`IRR` can give up, as Excel does:** `#NUM!` after many heavy losses, such as `=IRR({-2753,-351,119})`.
  - **`XIRR` refuses a guess** below 0 after a gain, and of 1 or more after a loss: `#NUM!`, as in Excel.
  - **`CONVERT`** uses Excel's values for `mmHg` and a few other units, and treats prefixes of temperatures as Excel does.
  - **Smaller ones:** `GAMMALN(1)` is exactly 0, `GAMMA.DIST(0,1,1,FALSE)` is `#NUM!`, and `WEIBULL.DIST(0,1,2,FALSE)` is 0.

- [#2222](https://github.com/chh-ay/sheetwrite/pull/2222) [`fb4b415`](https://github.com/chh-ay/sheetwrite/commit/fb4b415484dd3ed4bbecdb969e6f7f3ff15a126b) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo leave cells alone that someone else has written in since.
  
  - **A cell that you both wrote:** you typed 1, someone else typed 7 over it, and your undo or redo replaced the 7. Now the 7 stays, and the rest of your step is undone. The status bar says how many cells were left out, and the `history-step` event has the number as `spared`.
  - **Redo of inserted rows:** you inserted rows, someone else typed in them, and you pressed undo and then redo. The rows came back empty. An undo that would delete or cover what someone else wrote is now refused, and the message names the cell.
  - **An undo that stays refused:** the first refusal keeps the step, so it works again once the reason is gone. If the next undo is refused for the same reason, that step and the ones before it are given up, with a message. Before, such a step blocked every older one.

- [#2162](https://github.com/chh-ay/sheetwrite/pull/2162) [`decbec3`](https://github.com/chh-ay/sheetwrite/commit/decbec30aba955af8858061de6d816906eabb841) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** a cell can no longer hold a value of kind `"ref"`. Write a formula that names the other cell instead. A formula shows the same value, and it becomes `#REF!` when the row it names is deleted, as in Excel, where a `"ref"` cell went empty.
  
  Saved documents and operations that hold a `"ref"` value, or a packed block with `refs`, are refused with an error that shows the formula to write. A workbook that an earlier version exported to XLSX with such cells still opens with their formulas, but its Sheetwrite metadata is skipped with an `invalid-metadata` warning.
  
  - `{ kind: "ref", target }` in `CellValue`: use `{ kind: "formula", src: "=Data!A1" }`.
  - `refs` in a packed cell block: add the cells to `formulas`.
  - `Store.getRefTarget(addr)`: use `getFormula(addr)`.
  - `refs` in `ClipboardWindowView` and in a compact range history: read `formulas`.
  - `referenceSimulationLimit`: remove the option, because nothing needs the limit now.
  - `admissionReferenceEntriesScanned` and `admissionReferenceMapsMaterialized` in the paged statistics: remove them, because nothing is scanned.
  - The `"paged-reference-simulation"` issue: remove its case, because it can't occur.
  
  In `@sheetwrite/wasm`:
  
  - `referenceOffsets` and `referenceTargets` in a cell block: add the cells to `formulaOffsets` and `formulaSources`. The block writers of `CellStore` lose the two arguments.
  - `CellStore.referenceTarget`, `referencesTargeting` and `captureReferences`: use `formulaSource` or `captureSources`.
  - `referenceOffsets()` and `referenceTargets()` of `SourceSnapshot` and `RangeSnapshot`: use `formulaOffsets()` and `formulaSources()`.
  - `RangeSnapshot.exportMemoryState(sheet)`: call it without the argument.
  - `CellStore.persistedCellData(sheet)`: a record has seven fields before its formula text, without the source kind.

- [#2290](https://github.com/chh-ay/sheetwrite/pull/2290) [`764e594`](https://github.com/chh-ay/sheetwrite/commit/764e5943c4575830ffc96d07efc402f53344f2b5) Thanks [@chh-ay](https://github.com/chh-ay)! - **A large document that was saved opens again, as long as the memory has room for it.** Until now a workbook could grow past a size limit that was checked only when it was opened, so it was saved without a word and then refused. About 7,000,000 filled cells were enough (512 MiB of JSON), and people working together could reach the other limits sooner.
  
  - `createGrid` with a `snapshot` and `SheetwriteStore.fromSnapshot` apply `maxSheets`, `maxMetadataEntries`, `maxSerializedBytes` and `maxFilledCells` only when you set them. If you open documents of people you don't know, set the ones you relied on. `validateWorkbookSnapshot` keeps its defaults.
  - Opening is faster: 8,000,000 numbers in under 2 seconds instead of about 5, on a fast laptop. For this, opening no longer looks for getters in cells, symbol keys and named fields of arrays. Data from `JSON.parse` or IndexedDB never has them, so only an app that builds such a snapshot in its own code notices. `validateWorkbookSnapshot` still refuses them.
  - A document that needs more memory than is left is refused before it is opened, and the other open workbooks go on. A large one opens in a second engine first to find out, which then ends.
  - `replaceSnapshot` applies the `snapshotResourceLimits` that the store was created with. Before, it ignored them.
  - After a sync conflict, the server's copy of the document is taken whatever its size. It was refused from 32 MiB on, about 430,000 cells.
  - When a workbook with more than 25,000,000 filled cells opens, the grid's `data-problem` event says so with the new code `above-cell-limit`. Edits that add cells are refused until others are cleared.
  - An XLSX file can have 25,000,000 filled cells instead of 4,194,304 cells (`maxCells`), and one with more is refused while it is read, not after.

- [#2246](https://github.com/chh-ay/sheetwrite/pull/2246) [`a3d3022`](https://github.com/chh-ay/sheetwrite/commit/a3d3022728eb372b715e8155d282ccf9e1d27f84) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine's search loads when Find opens or the first search runs, as the engine family `search`, so that pages that never search don't download it. Searching doesn't wait for it. Until it arrives, Sheetwrite finds the same cells in JavaScript, which takes longer on a large sheet. `loadEngineFamilies(["search"])` loads it earlier.
  
  If you call `CellStore.search` or its `findTexts…` methods from `@sheetwrite/wasm` directly in a browser, call `await families.load(["search"])` first.
  
  Find in JavaScript, which a custom store also uses, now finds `TRUE` and `FALSE` with Match case, numbers from 1e21 up and below 1e-6 by their digits, and `i` with a wildcard search for `ı`, as the engine does. Replace follows the same rule for `ı`.

- [#2150](https://github.com/chh-ay/sheetwrite/pull/2150) [`3019d68`](https://github.com/chh-ay/sheetwrite/commit/3019d6853bd80888776aaf2d857f27ed8c2580f6) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula finds a sheet by its name only, as in Excel. It used to try the sheet's `id` first. In a workbook where the sheet with the id `sheet1` was renamed to "Data" and a new sheet was named "Sheet1", `=sheet1!A1` read the "Data" sheet and `=Sheet1!A1` the new one; now both read "Sheet1". `INDIRECT` follows the same rule.
  
  **Breaking:** a sheet id in a formula no longer works. `='sales-2024'!A1` becomes `='Sales 2024'!A1`. An id that is no sheet's name shows `#REF!`; an id that is also another sheet's name now reads that other sheet. This applies to saved workbooks too: if your code wrote ids into formulas or `INDIRECT` texts, replace them with the names before you load the workbook.

- [#2143](https://github.com/chh-ay/sheetwrite/pull/2143) [`c542079`](https://github.com/chh-ay/sheetwrite/commit/c5420798e4c337d1fcb97a7c31b09c393ad5c4ae) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** a sheet can no longer be larger than Excel's, 1,048,576 rows by 16,384 columns. `maxRowsPerSheet` and `maxColumnsPerSheet` still lower the limit, but a higher value is refused when you set it: formulas can't name the cells past Excel's last row and column. If your data has more rows, split it over several sheets, or use a paged data source that filters on the server.

- [#2401](https://github.com/chh-ay/sheetwrite/pull/2401) [`6878a0d`](https://github.com/chh-ay/sheetwrite/commit/6878a0dd7199f0cfb499026439be34bb83508bf3) Thanks [@chh-ay](https://github.com/chh-ay)! - **An array formula or a pivot table that runs past a sheet's last row or column calculates whole, as in Excel.** Until now it showed `#SPILL!` there. It still does past row 1,048,576 or column XFD, or where a cell is in the way.
  
  - Formulas that read the array and XLSX export get all of its values. A grid whose sheet has fewer rows than the array shows the part that fits.
  - Adding rows or columns at the end of a sheet no longer calculates every formula of the workbook. With 100,000 formulas it takes a fraction of a millisecond in place of 6 ms.
  - All array formulas and pivot tables of a workbook together can fill 8,388,608 cells, eight full columns, instead of two. Past that, a formula still shows `#NUM!`.

- [#2183](https://github.com/chh-ay/sheetwrite/pull/2183) [`1182593`](https://github.com/chh-ay/sheetwrite/commit/11825934f7d4a511bd8afe26023fc1026c0c77f9) Thanks [@chh-ay](https://github.com/chh-ay)! - - **Part of a spill can be cut, inserted or deleted**, as in Excel: its cells move as empty ones and the spill stays. Before, the edit was refused. Undo of a cut into a spill works for the same reason.
  - **Hiding many rows is fast:** 5,000 rows on a sheet of 200,000 took 4.5 s, and undoing their deletion as long; both now take under 0.1 s.
  - **A table row that is moved to the table's last place** can be undone. Before, undo was refused.

- [#2327](https://github.com/chh-ay/sheetwrite/pull/2327) [`4ba0d1b`](https://github.com/chh-ay/sheetwrite/commit/4ba0d1b4253c206b24b32a27c439367fce8d6a25) Thanks [@chh-ay](https://github.com/chh-ay)! - A style has Excel's properties, names and units, and the cells of XLSX files keep all of it: theme colors with their tint, all 13 border styles, superscript, a font's family and character set, the reading order, and whether a cell is locked or hides its formula. Before, a file lost them when it was opened and saved.
  
  - **Off stays off.** In a bold column, the Bold button can turn bold off for a cell. The same goes for italic, underline, strikethrough and wrap, also after saving, in XLSX files and after undo.
  - **A cell's format is whole, as in Excel.** A cell shows its own format, else its column's, else the workbook's `plainStyle`, and never a mix. So a later change of a column's format doesn't reach cells that have their own. `styleRange` and the ribbon start from what a cell shows, so making a cell bold keeps its column's fill.
  - **A column of an XLSX file has the number format that the file gives it,** as in Excel. Before, it took the format that all its formatted cells had. With one cell in `0.00%`, typing 5 into an empty cell below it showed a percentage; now it shows 5.
  - **Dates and amounts from XLSX files look as in Excel.** A file names Excel's built-in formats only by number, and 15 of them had another format here or none. The short date, for example, showed 12-24-26 and now shows 12/24/2026.
  - **The cell editor shows text where the cell does.** In a tall row it was always in the middle, also over text at the top.
  - **Wrong styles are refused** with a message that names the field, such as "style.bold doesn't exist. In a style, it is font.bold."
  
  **Breaking:** the type `CellStyle` is gone; use `Style`. Sizes are in points, not pixels.
  
  ```ts
  // Before
  grid.styleRange(range, {
    bold: true,
    fontFamily: "Georgia",
    fontSize: 16,
    color: "#1f3a5f",
    backgroundColor: "#eef1f5",
    align: "right",
    verticalAlign: "middle",
    wrap: true,
    textRotation: 45,
    numberFormat: "0.0%",
    border: { all: { color: "#cccccc", width: 1 }, bottom: { color: "[#111111](https://github.com/chh-ay/sheetwrite/issues/111111)", width: 2 } },
  });
  
  // After
  const thin = { style: "thin", color: "#cccccc" } as const;
  grid.styleRange(range, {
    font: { bold: true, name: "Georgia", size: 12, color: "#1f3a5f" },
    fill: { solid: "#eef1f5" },
    alignment: {
      horizontal: "right",
      vertical: "center",
      wrapText: true,
      rotation: { degrees: 45 },
    },
    numberFormat: { code: "0.0%" },
    borders: { left: thin, right: thin, top: thin, bottom: { style: "medium", color: "[#111111](https://github.com/chh-ay/sheetwrite/issues/111111)" } },
  });
  ```
  
  **Breaking:** text is at the bottom of its cell, as in Excel. It was in the middle. To have the old look, set it once:
  
  ```ts
  const workbook: Workbook = { ...rest, plainStyle: { alignment: { vertical: "center" } } };
  ```
  
  **Breaking:** 0.9.0 doesn't open workbooks, edits or version histories that 0.8 or older saved. Save each workbook as an XLSX file with 0.8 and open that file. Values, formulas, rules, charts, PivotTables and nearly all formats come along. These don't: the format of column headers (`headerStyle`) and number formats in conditional formats, which the import's warnings name, and colors that aren't written as `#rrggbb`, such as `red`, which 0.8 leaves out of the file without a warning. A border of width 3 gets width 2, and a date column without a number format now shows dates. Keep the old workbook until you have looked at the new one. `schemaVersion` in a snapshot is now `2`; one with `1` is refused with a message that says this.
  
  **Also breaking:**
  
  - `getCell(...).style` is `null` for a cell without a format of its own. It was `{}`.
  - `getFocusCellStyle()`, the `styles` of `getVisibleWindow()` and custom cell renderers give a `PaintedStyle`: what the grid paints, with colors as `#rrggbb` and sizes in pixels.
  - `grid.actions.setFontSize(size)` takes points. `setVerticalAlign("middle")` is `setVerticalAlign("center")`, and `setTextRotation(45)` is `setTextRotation({ degrees: 45 })`.
  - Colors are `#rrggbb`; other CSS colors are refused.
  - `sanitizeCellStyle` and `isCellFontFamily` are gone. The engine checks every style, and a font name can be any text of up to 31 characters.
  - `CellAlign`, `CellVerticalAlign`, `CellTextRotation` and `CellUnderline` are now fields of `Alignment` and `FontStyle`. `CellBorders` is `Borders`, `CellBorder` is `Border`, `CellPatternStyle` is `PatternStyle`, and `CellGradientFill` is `Gradient`.

- [#2124](https://github.com/chh-ay/sheetwrite/pull/2124) [`ecf7d0f`](https://github.com/chh-ay/sheetwrite/commit/ecf7d0f97fb42ce6e082550c5860a7b15e90c91d) Thanks [@chh-ay](https://github.com/chh-ay)! - `SyncCoordinator` sends local edits whether or not the app listens to remote edits. Calling the function that `subscribe` returns, or a remote source that failed, used to stop sending without an error until `setOnline(true)`.
  
  - A remote stream that ends by itself sets `state.connection` to `"error"` and fires an `error` event, as a stream that fails does. Before, it stayed `"online"`.
  - `state.connectionError` says why remote edits stopped arriving. Call `subscribe` again to receive them: `setOnline(true)` no longer hides a broken source. The error ends by itself when remote edits arrive again, for example after a second try at filling a version gap.
  - The version history panel says when changes from other people are not arriving, and saves a version while only the remote source is broken.
  
  **Breaking:** `flush()` resolves to an object that says whether every local edit is saved, instead of an array.
  
  ```ts
  // Before
  const responses = await sync.flush();
  if (sync.pendingCount === 0) showSaved();
  
  // After
  const result = await sync.flush();
  if (result.status === "saved") showSaved();
  else showWaiting(result.reason); // "offline", "conflict", "sending" or "destroyed"
  // result.responses holds the server's responses
  ```

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - Table references work as in Excel, when typed and in XLSX files.
  
  - `=SUM(Sales)`, `=Sales[#All]`, `=SUM(Sales[[Q1]:[Q4]])`, `=Sales[[#This Row],[Price]]` and combined sections such as `[[#Headers],[#Data],[Price]]` calculate. `=Sales[@Price]` also works in a cell beside its table.
  - An exported file spells table references as Excel saves them, for example `Sales[[#This Row],[Price]]` for `[@Price]`, and an import shows them as Excel does.
  - A table header may hold any character.
  - **Breaking:** in a formula, a column name needs `'` before each `[`, `]`, `#`, `'` and `@`, as in Excel: `=SUM(Sales[It's])` is now `=SUM(Sales[It''s])`. After `@`, a name with a `:` or such a character needs its own brackets: `=[@Time: start]` is now `=[@[Time: start]]`. The formula bar offers the right spelling for the old one.
  - Defined names follow a table or column that is renamed.
  - **For code that calls the engine directly:** `formulasToXlsx`, `formulasFromXlsx` and `formulasForXlsxExport` take an optional last argument, `{ names, holder }`, with the names of the workbook's tables and the table that holds the formulas. `convertXlsxFormulas` and `exportXlsxFormulas` take both as required arguments.

- [#2368](https://github.com/chh-ay/sheetwrite/pull/2368) [`e555260`](https://github.com/chh-ay/sheetwrite/commit/e55526059cd5ae296c8cdc97568e800e916cdeb3) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine alone decides whether a table fits the workbook:
  
  - `assertWorkbookTables`, `validWorkbookTable` and `WorkbookTableResourceLimits` are removed. Use `validateWorkbookSnapshot` to check a saved workbook.
  - `DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS` keeps `maxTables`, `maxColumnsPerTable` and `maxNameLength`.
  - `CellStore.setTable` takes `isNew` as its last argument, and refuses a new table whose ID is taken.
  - Merging filled cells in a table is refused at once. Before, a dialog first asked which values may be discarded.
  - The error texts `workbook-table-invalid` and `workbook-table-limit-exceeded` are gone. A store that can't open a table throws `store-table-invalid` with the code `invalid-snapshot`, also when there are too many tables.

- [#2345](https://github.com/chh-ay/sheetwrite/pull/2345) [`00cba38`](https://github.com/chh-ay/sheetwrite/commit/00cba38f45335f4c1db1f03c02018363e93058cd) Thanks [@chh-ay](https://github.com/chh-ay)! - Tables follow inserted, deleted and moved rows and columns as in Excel:
  
  - A row from elsewhere can be moved into a table. It was refused.
  - `removeRows` refuses to delete all rows of data of a table and keep the rest. The grid's own Delete still leaves one empty row, as Excel does.
  - A column inserted into a table is called `Column1`, `Column2` and so on, instead of having the name of the sheet's column.
  - Undo brings back formulas such as `=ROWS(Sales[#Totals])` after a table without a totals row was deleted. They stayed `#REF!`.
  - Cells in a table can't be merged, as in Excel. A file with merged cells on a table opens with the cells split, and the import report names them. If someone else makes a table on cells you merged, they are split, and a message says so.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - - **A saved workbook that couldn't be opened again:** deleting rows could take a table's header or totals row, while the table still claimed to have both. With one row left, the workbook was refused on opening. Rows of a table now follow Excel's rules, and a workbook in that state opens: the setting that can't be true is dropped, and `validateWorkbookSnapshot` lists it in `repairs`. Development builds report a workbook that couldn't be opened as it was saved.
  - **Deleting rows of a table, as in Excel:** the header row goes only together with the whole table. Without its totals row, a table goes on without totals. A table that would lose all of its data keeps one empty row.
  - **Moving rows in a table, as in Excel:** they trade places among the rows of data. Moving the header, the totals or a data row out of the table is refused. The table keeps its size, and undo works.
  - **Merged cells:** moving some of a merged cell's rows or columns is refused, as in Excel. Before, it could throw "Merged regions may not overlap". A row or column that lands inside a merged cell takes it apart.
  - **Rows that someone else deleted or moved are never refused for these reasons.** If their edit cuts through a table or merged cell that you just made, the table goes on with the rows that stayed, and the merged cell is taken apart.

- [#2230](https://github.com/chh-ay/sheetwrite/pull/2230) [`0358ba6`](https://github.com/chh-ay/sheetwrite/commit/0358ba65db51f2b4e588a0c76771de9380bd8ebc) Thanks [@chh-ay](https://github.com/chh-ay)! - Texts sort and compare in the order Excel puts them, in every script: the sheet's sort, `SORT`, `<`, `>`, sorted lookups, and the lists of filters, slicers and pivots.
  
  - Accents decide only between texts with the same letters, so `Ärger` stands between `Arger` and `azur`, not after `zebra`.
  - Hyphens and apostrophes decide last, also in formulas.
  - `=`, `XLOOKUP`, `XMATCH`, `COUNTIF`, `SUMIFS`, `UNIQUE`, `GROUPBY`, `SWITCH` and the database functions call two texts equal when Excel does: `straße` and `strasse`, or `é` written as one character or as two.
  
  **Upgrade:** sorted results change for texts with accents, signs, hyphens or letters outside English. `UNIQUE`, `GROUPBY` and `COUNTIF` can count texts together that they kept apart before. To keep such texts apart, compare them with `EXACT`.

- [#2322](https://github.com/chh-ay/sheetwrite/pull/2322) [`c06e0ed`](https://github.com/chh-ay/sheetwrite/commit/c06e0edcb3b7fb8b7170317d5304f580596e061f) Thanks [@chh-ay](https://github.com/chh-ay)! - The `theme` option colours everything in the grid, not only the canvas. The cell editor, the date picker, the list and checkbox of data validation, the freeze bars and charts showed the default colours of the stylesheet, brown freeze bars for example, unless the app also set the `--sheetwrite-*` properties.
  
  Two things change for an app that sets these properties itself:
  
  - **Changing them later**, for example when the page turns dark: call `grid.replaceTheme(undefined)` after the change, or `grid.replaceTheme(theme)` with your `theme` option. The cells have always needed this call. The parts over the cells followed without it, so a grid could be half dark; now everything changes together.
  - **Setting them on `.sheetwrite-viewport`** no longer has an effect. Set them on the element you pass to `createGrid`, or on one around it, or pass the colours as `theme`.
  
  The new `freezeBars: false` in `config` hides the two bars that a user drags to freeze rows and columns, for a small grid in a page.

- [#2201](https://github.com/chh-ay/sheetwrite/pull/2201) [`27742d1`](https://github.com/chh-ay/sheetwrite/commit/27742d1a52dac9f612f937574237b57faf76fd80) Thanks [@chh-ay](https://github.com/chh-ay)! - `TODAY()` and `NOW()` show the user's local time, as Excel does, daylight saving time included. They used UTC before, so `TODAY()` was a day off for some hours of each day. A date typed without a year, such as `Jan 15`, takes the year from the same clock.
  
  `store.recalculateVolatile(date)` shows the date in local time too. For a result that is the same in every time zone, pass a local time such as `new Date(2026, 6, 13, 18)` instead of a fixed instant.

- [#2237](https://github.com/chh-ay/sheetwrite/pull/2237) [`8df049f`](https://github.com/chh-ay/sheetwrite/commit/8df049fe78b408f37f16362da1eb6f9c094ec62c) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing into a cell and pasting text read numbers, dates and amounts as Excel does, with the same rules as CSV files:
  
  - `$4.50` gets Excel's currency format, which shows negative amounts in red and in parentheses.
  - `0x10` stays text. Text with spaces around it, such as ` TRUE `, stays text in a General column.
  - Numbers with more than 15 digits keep 15, as in Excel. Pressing Enter on an unchanged cell keeps its number exactly.
  - A column's `numberLocale` counts everywhere: 1.5 opens as `1,5` in a German column, a paste and Replace read text in it, and `£5` in British, `¥500` in Japanese or `CHF 5` in Swiss columns are amounts.
  - Enter on an editor whose text you didn't change no longer overwrites what someone else wrote in the cell meanwhile.
  - A `currency` column keeps `59,00` as text instead of making it 5,900. A `date` column takes the dates Excel reads in the column's locale, so in US English `25/12/2026` and `2024-01-02T03:04` stay text.
  
  Your own formula bar: `getActiveCellInput()` and `getCellInput()` give the text in the column's locale, and now that locale too. Pass it on, or `1,234` in a German column becomes 1234: `parseCellEntry(text, input.format, undefined, input.numberLocale)`.
  
  **Breaking:** `parseCellEntry` replaces `parseCellInput`, `parseCellLiteralInput` and `parseCurrencyInput`. It returns what the cell stores and, in a `general` column, the number format that shows the entry as typed. It needs a loaded engine, so call `await initSheetwrite()` once before.
  
  ```ts
  // before
  const value = parseCellInput(text, "general");
  const amount = parseCurrencyInput("$1,234.50");
  
  // after
  const { value, numberFormat } = parseCellEntry(text, "general");
  const amount = parseCellEntry("$1,234.50", "currency").value;
  ```

- [#2161](https://github.com/chh-ay/sheetwrite/pull/2161) [`d844ff5`](https://github.com/chh-ay/sheetwrite/commit/d844ff5d8cceafc5636c0b1a7bf02bff04802837) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo return to exactly the values each step had:
  
  - Undo no longer loses a step. After typing into a row and deleting that row,
    the second undo brought back nothing and undid the step before the typing.
  - A single change that adds, deletes or moves cells and also writes some is
    undone from its last operation to its first. Deleting row 2 and typing in
    row 5 in one transaction lost the value that row 6 had, and redo wrote into the
    wrong row. Moving cells and then merging over them could not be undone at all.
  - When someone else deletes some of the rows a step wrote, undo restores the
    others. When all of them are gone, undo says so and changes nothing, instead of
    undoing the step before it.
  
  `history-step` events have a new field, `shortened`, which is `true` when someone
  else deleted cells of the step.

- [#2164](https://github.com/chh-ay/sheetwrite/pull/2164) [`abab42b`](https://github.com/chh-ay/sheetwrite/commit/abab42b4558b9083e032dd581a3b63b16b71660a) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo of deleted or moved rows and columns brings back everything they took, as in Excel:
  
  - **Formulas:** `=SUM(C1:C10)` is `=SUM(C1:C10)` again after row 10 is deleted and restored, and `=F1` no longer stays `=#REF!`. This holds on every sheet and for table references.
  - **Around the cells:** names, tables, notes, links, merges, row heights, conditional formats, validation rules and protected ranges.
  - **A refused transaction** that deleted rows on the way leaves the document as it was.
  
  References change as Excel changes them:
  
  - A range loses an end that is cut to another sheet: with B1 cut away, `=SUM(B1:B9)` is `=SUM(B2:B9)`.
  - `=SUM(A5:A1048576)` becomes `=SUM(A4:A1048576)` when row 1 is deleted, and no longer `=SUM(A4:A1048575)`.
  - A name whose cells are deleted or pasted over stays and reads `#REF!`. Before, a deleted one was gone and its formulas read `#NAME?`.
  
  Undo leaves a note, merge, name, rule or setting alone when someone else has changed it since. If they added, deleted or moved rows or columns in the meantime, cells, formulas, notes, merges and row heights come back in their new place; a name whose cells you deleted is left out. A cell into which someone else has sorted another value stays as it is.
  
  A refused undo stays in the list when it can work later, for example once rows are loaded. One that is too large never can, so it is given up with a message, as before. If it moved cells, the steps before it go too, because they would write to the wrong cells.
  
  Two fixes on the way: a formula that spilled from another sheet and became `#REF!` left its old values below it, and a merge could shrink to a single cell.
  
  In `@sheetwrite/wasm`, `addRows`, `removeRows`, `insertCols` and `removeCols` return the formulas that undo has to write again (`LostFormulas`), or `undefined` when they refuse, instead of `true` or `false`. `moveLosses` and `moveCellsLosses` return `MoveLosses`. `rangeAfterCellMove` is new.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - When a paged sheet holds as many unsaved cells as `dirtyCellLimit` allows:
  
  - Undo and redo still work. They were refused until enough changes were saved.
  - The grid tells the user in a notice why another edit changed nothing and what to do: "A sheet can hold 1,000,000 changed cells that aren't saved yet, and this would be more. Save your changes, then try again." Before, only the `mutation-rejected` event said something, in words for developers.

- [#2312](https://github.com/chh-ay/sheetwrite/pull/2312) [`08dd294`](https://github.com/chh-ay/sheetwrite/commit/08dd29442d2069ec81e5dae0930ce8c49f4f3ddf) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** a limit that does not exist is refused with an error, not ignored. This holds for `snapshotResourceLimits`, for `resourceLimits` of `validateWorkbookSnapshot`, for `transactionResourceLimits` and for `limits` of `openCsv` and `previewCsv`; limits for XLSX files and sync already worked like that. In plain JavaScript, an app that still sets `maxDenseCells`, `maxLocalPagedCells` or `maxLogicalCellsPerSheet` would otherwise have opened files without the protection it asked for. The error names the limit to set instead: `maxFilledCells`.

- [#2421](https://github.com/chh-ay/sheetwrite/pull/2421) [`7543c26`](https://github.com/chh-ay/sheetwrite/commit/7543c269b93e921efd0f572e22e69295932cc61c) Thanks [@chh-ay](https://github.com/chh-ay)! - Comparing two versions names removed, added and moved rows and columns. Before, `archive.diffVersions` and the **Version History** panel left out a deleted row with its data, and could say "No changes between these versions" when a row was deleted or moved.
  
  - `HistoryDiffPage` has a new `lines` list: which rows and columns were added, removed or moved, and by whom.
  - The cells of removed rows and columns are in the new `removedCells` and `removedDetails`. With `cells`, they count towards `maxEntries`.
  - When an automatic version between the two was removed, the cells of rows and columns added in that time are compared, too.
  - If a part of the versions can't be compared, `diffVersions` rejects with the code `integrity`. Before, that part counted as unchanged.
  
  **Breaking:** `HistoryDiffCursor` has a new field, `removed`. Pass a `cursor` back unchanged, as before; don't build one yourself.
  
  **Breaking:** in `@sheetwrite/wasm/history`, `DiffKernel` has new methods. A call that can't answer throws an error with the reason.

- [#2303](https://github.com/chh-ay/sheetwrite/pull/2303) [`6611e20`](https://github.com/chh-ay/sheetwrite/commit/6611e20c912951da6021b08b6c11d0cbd11ca65e) Thanks [@chh-ay](https://github.com/chh-ay)! - **Large workbooks with charts or pivot tables open with much less memory.** Until now a single chart, pivot table or slicer sent all cells of the file through JavaScript when it was opened with File > Open. Now they stay in the engine, as they already did for other files. Workbooks with a data model still take the slower way.
  
  File > Open no longer refuses a workbook because its snapshot would be longer than 512 MiB as JSON text. `maxTotalUncompressedBytes` still limits the unpacked file, and `fromXlsxWorkbook` keeps both limits.
  
  - `XlsxSourceDependency.digest` is optional. A file that was opened with File > Open has no fingerprint of its cell values. If you export a snapshot of it without its store, charts and pivot tables that Sheetwrite keeps but can't show are left out, with a warning; export the store or the grid instead. `fromXlsxWorkbook` followed by `toXlsxWorkbook` keeps them as before.
  - A store trusts the kept parts of a saved document. If you change cells in a saved document outside a store, remove `workbook.xlsxSource` from it, or a kept chart can show its old values in Excel.

- [#2249](https://github.com/chh-ay/sheetwrite/pull/2249) [`cb5c15e`](https://github.com/chh-ay/sheetwrite/commit/cb5c15edd36ca641805210a04e51f3f93b84a582) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes the cells of an open workbook straight from the engine, a few rows at a time. A large workbook takes about half the time, and the page keeps reacting while the file is made. Exporting a `WorkbookSnapshot` takes longer than before, because it is opened as a workbook first: if you have the store, pass that to `toXlsxWorkbook`. Users and your app can go on editing meanwhile: the file has the workbook as it was when the export started writing, also when it is read as a stream.
  
  A file has more of what the grid shows:
  
  - An export waits for functions and data model rows that are still loading. Before, their formulas and pivot tables could be missing their values.
  - A plain `WorkbookSnapshot` is exported with the results of its formulas.
  - A pivot table's cells are its current output alone. Before, rows of an older, longer output could stay below it, and the label in its corner was missing.
  - A formula whose text result reads like an error, such as `"#VALUE!"`, stays a text.
  
  **Breaking:** the options `compression` and `resourceLimits.maxSharedStrings` are gone. Every export gives the same bytes in every runtime, as `"deterministic"` did, and is faster than `"native"` was. `resourceLimits.maxOutputBytes` counts the bytes of the finished file, and `maxTotalUncompressedBytes` and `maxEntryUncompressedBytes` count what the file unpacks to. An export from a grid isn't refused any more because its snapshot would be too large.

- [#2391](https://github.com/chh-ay/sheetwrite/pull/2391) [`4cbe5f0`](https://github.com/chh-ay/sheetwrite/commit/4cbe5f0f365ab21e4753c816bc2e3e5463996698) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving an XLSX file keeps more, and its warnings say what to do.
  
  - A workbook with more cell formats than Excel can open keeps 63,950 of them. The other cells keep only their number format and protection, and a warning says so. Before, saving stopped with an error above 65,536 formats, and Excel repaired files above about 64,000.
  - Conditional formats keep their number format when a file is saved.
  - Opening a file with named cell styles, such as Good, gives a warning: the cells keep their look but no longer follow the style.
  - A warning says in a sentence what was lost, and gives no internal names.
  - The command `inspect --json` has `message`, a whole sentence, instead of `name` under `notRead`.

### Patch Changes

- [#2412](https://github.com/chh-ay/sheetwrite/pull/2412) [`b132804`](https://github.com/chh-ay/sheetwrite/commit/b1328046b871e78ee0d4e37db6dcb590de923899) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved document whose formulas need a part of the engine that loads later, such as `FACT`, `ROMAN` or `DEC2BIN`, shows their results as soon as it opens. Before, those cells stayed gray until somebody edited a cell.
  
  `families.onAsked(listener)` of `@sheetwrite/wasm` tells when an engine call needs a part that isn't loaded. Code that uses that package without `@sheetwrite/core` calls `families.loadPending()` there.

- [#2386](https://github.com/chh-ay/sheetwrite/pull/2386) [`1d94690`](https://github.com/chh-ay/sheetwrite/commit/1d94690f84d25f8fab03408343ca43e8fd9e7853) Thanks [@chh-ay](https://github.com/chh-ay)! - What opens at a cell stays whole near the grid's edges. In the last rows, the grid's lower edge used to cut off a cell's drop-down list, the list of functions, the argument help and a formula's result; they now open over the cell when there is no room below it. In the last columns they move left instead of being cut off or squeezed.

- [#2298](https://github.com/chh-ay/sheetwrite/pull/2298) [`4b27b1b`](https://github.com/chh-ay/sheetwrite/commit/4b27b1b5932528141f2365d90a3f1ae16cb43185) Thanks [@chh-ay](https://github.com/chh-ay)! - `.xlsx` files with charts open faster, most of all large ones: each chart is now checked by itself, not together with every column of the workbook. In a workbook with a dashboard, the charts on worksheets are now editable. Before, they were only kept in the file.

- [#2291](https://github.com/chh-ay/sheetwrite/pull/2291) [`54c03cc`](https://github.com/chh-ay/sheetwrite/commit/54c03cc8c8059c05abf16b54cbc6dc81d404d892) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas over a range that is longer or wider than its sheet count all of its empty cells, as in Excel. A file that ends at row 100 showed wrong numbers for `A1:A1000` or `A:A`, without an error:
  
  - `COUNTBLANK`, `COUNTIF` and `COUNTIFS` count the empty cells past the last row or column when they match. `=COUNTBLANK(A1:A20)` over 8 rows with one empty cell shows 13, not 1.
  - `SUMIFS`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` accept ranges on sheets of different length.
  - `MATCH`, `XMATCH`, `XLOOKUP` and `LOOKUP` search the range as you write it: a range four columns wide is no list for `MATCH`, even if the sheet has only one of them, and searches that halve the range count its empty end.
  
  Formulas nested in a range argument, such as `=MATCH(1,IF(…,A1:A2,1))` or `=COUNTIF(IF(…,A1:A2,B1:B2),1)` inside each other, no longer take two or three times as long with every level.

- [#2460](https://github.com/chh-ay/sheetwrite/pull/2460) [`3b6393b`](https://github.com/chh-ay/sheetwrite/commit/3b6393b0e14c728b9088e5f7b894b2119a3524f1) Thanks [@chh-ay](https://github.com/chh-ay)! - Ctrl+Arrow no longer throws an error while rows of the sheet are still loading. The selection stays where it is, because nobody knows yet where the data ends.

- [#2375](https://github.com/chh-ay/sheetwrite/pull/2375) [`bdf7537`](https://github.com/chh-ay/sheetwrite/commit/bdf75370b62b4883b9e70aba4aafad6f008f425a) Thanks [@chh-ay](https://github.com/chh-ay)! - A list of operations that removes a sheet and then moves cells onto it is refused as a whole, with "Sheet … does not exist". Before, `applyTransaction` removed the sheet, skipped the move and answered `applied`, and the grid threw "unknown sheet" with the sheet already gone.

- [#2416](https://github.com/chh-ay/sheetwrite/pull/2416) [`d56431c`](https://github.com/chh-ay/sheetwrite/commit/d56431cc4ead81df586e54707b8c2bc7e281a30a) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook whose table header was typed over in 0.8.1 is repaired when it opens. 0.8.1 changed only the cell, and Excel called the exported file damaged. The column takes the cell's text now, formulas follow, and a warning names each column. An empty header cell gets the column's name. Formulas such as `=[@Units]*2` in files from 0.8.1 work again, too.

- [#2139](https://github.com/chh-ay/sheetwrite/pull/2139) [`767058e`](https://github.com/chh-ay/sheetwrite/commit/767058efcadcbebdef58d16c708853293f01e309) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.dataEdge(row, col, dRow, dCol)` returns `col` when `dRow` and `dCol` are both 0. It used to run forever and freeze the page.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.beginEdit(row, col)` on a cell outside the view scrolls the grid to that cell and opens the editor there. The browser used to scroll the grid's own box instead, which shifted the headers and cells and left the editor in blank space.

- [#2334](https://github.com/chh-ay/sheetwrite/pull/2334) [`0c5dc63`](https://github.com/chh-ay/sheetwrite/commit/0c5dc639cebda3e2d817ac4b842a8aada2bb01e6) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo, redo and everyone else who has the workbook open get exactly what an edit changed. When an edit had one part that can't be made, such as a merge of a single cell, and also changed which of two overlapping array formulas gets the cells, that second part was missing: undo took a step too many, and other people could see the other array.

- [#2406](https://github.com/chh-ay/sheetwrite/pull/2406) [`5cd6f52`](https://github.com/chh-ay/sheetwrite/commit/5cd6f522caf290aba5840f75feed822a62ed070f) Thanks [@chh-ay](https://github.com/chh-ay)! - A file of the engine that comes from another version, for example out of a cache after an update, never runs with your engine. Before, such a file could join it, and formulas then showed wrong numbers or errors without any message. Or it was refused, and the formulas that need it stayed `#GETTING_DATA` for good.
  
  Now it counts as a file that failed to load: Sheetwrite tries it again past the browser's cache. If the right file doesn't come, the grid emits `engine-family-error`, and `error.cause` names the file.

- [#2312](https://github.com/chh-ay/sheetwrite/pull/2312) [`08dd294`](https://github.com/chh-ay/sheetwrite/commit/08dd29442d2069ec81e5dae0930ce8c49f4f3ddf) Thanks [@chh-ay](https://github.com/chh-ay)! - When the grid refuses an edit of cells, notes, rows, columns or tables, it says why, once. Fill Down over hundreds of thousands of rows, typing into a protected cell, a note on one, or an undo that can't be done changed nothing and showed nothing. Now a notice tells the reason, such as "A5:A10 is protected, so nothing was changed." or "This change is too large to make in one step, so nothing was changed. Try it on fewer cells." In a grid with `mutationPolicy: "partial"`, it names the protected cells that an edit left out. Edits from your own code still tell only your code, in their result.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - Filters and view sorts run again only when you apply them, as in Excel. Inserting, removing, moving, hiding or showing a row, and adding a link or a picture, also filtered and sorted the whole sheet again, so a row you had just edited could disappear or jump. Now every shown row stays where it is, a new row shows beside its neighbour, and undoing a removed row brings it back without moving the others. **Data › Reapply** still filters again.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - Find no longer misses very large and very small numbers, such as 1E+300 and 1E-300, in a column without a number format. It lost them a moment after the find bar opened.

- [#2253](https://github.com/chh-ay/sheetwrite/pull/2253) [`16679b4`](https://github.com/chh-ay/sheetwrite/commit/16679b4675f4a7828bef2bbe567717d05fc1efcc) Thanks [@chh-ay](https://github.com/chh-ay)! - Find is right when a page has two grids. It could miss a number in a number format, or match the number behind a date: `1` in a cell that shows "January". The same happened after another grid on the same store closed its find bar, and after `releaseEngineMemory()`.

- [#2420](https://github.com/chh-ay/sheetwrite/pull/2420) [`6b942bf`](https://github.com/chh-ay/sheetwrite/commit/6b942bf0be322e961aeb504ebf192bba82c60d95) Thanks [@chh-ay](https://github.com/chh-ay)! - Dates in Japanese, Chinese and Korean workbooks stay dates. Excel saves some of their formats only as a number (27 to 36 and 50 to 58). Sheetwrite showed such a date as a plain number and lost its format when it saved the file. Now it shows the date as English Excel does, and a cell keeps the number of its format. The import warns about a number that has no format, and keeps it, too.
  
  If something in the hidden sheet with Sheetwrite's own data can't be read, only that entry is left out, and a warning names it. Before, one such entry lost everything in that sheet: the headers and keys of the columns, their languages, protected ranges and dashboards. A warning about lost protection always comes, also after the 64 that an import gives at most, and says in `lost` what is affected.
  
  Validation rules that Excel's format can't hold come back from that sheet when Sheetwrite opens the file again: checkboxes, lists that also take other values, and lists of more than 255 characters. If another program has saved the file in between, the long lists are left out and named in a warning, because their cells may have moved. A rule that somebody deleted in Excel stays deleted, and a file no longer fails to open because a protected range ends below its last row.
  
  After another program has saved the file, Sheetwrite takes more care with its own data. Notes, links, conditional formats and row groups that were all deleted there no longer come back. The columns of a table find their IDs by name, so a relationship in the data model still joins the right columns when a column was inserted or moved. Protected ranges stay on the cells they had, also in a sheet that Excel protects itself, and a warning names them, because the cells may have moved.

- [#2490](https://github.com/chh-ay/sheetwrite/pull/2490) [`991deea`](https://github.com/chh-ay/sheetwrite/commit/991deea8203a221b06cdd6a5008ab8873d3d6217) Thanks [@chh-ay](https://github.com/chh-ay)! - In an edit of `Workbook`, formulas follow a renamed defined name, as in Excel: after `Total` becomes `Orders`, `=Total+1` is `=Orders+1` and keeps its value. The names in rules, charts and sparklines follow too, and so do formulas that an undo brings back. The grid doesn't use these edits yet.
  
  A formula can name the workbook's own name with `[0]!`, as Excel's files do: `=[0]!Rate+1` reads the workbook's `Rate` also on a sheet that has a `Rate` of its own, or beside a variable `rate` of `LET`. Renaming never changes a result, so a renamed name gets this form where its new name alone would mean something else.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - On a sheet with `datasourceStorage: { mode: "paged" }`, a formula that reads rows still loading shows `#GETTING_DATA` until they arrive, also when it handles errors. With half of `A1:A10` loaded, `=IFERROR(SUM(A1:A10),0)` showed 0, and `=IF(ISERROR(A8),"missing","ok")` showed "missing" for a row that was on its way. `ISBLANK`, `ISNUMBER`, `TYPE` and `CELL` wait in the same way. In dense storage, formulas still calculate with the rows that are there.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - A `#GETTING_DATA` that a file holds as a value is an ordinary error again, as in Excel, also when other formulas pass it on: with `=A1` in B1, `=IFERROR(B1,"x")` shows `x` instead of loading forever. And a formula that reads a cell of a page that isn't loaded yet waits for it: `=IFERROR(Data!A6,0)` used to show 0 until the page arrived.

- [#2381](https://github.com/chh-ay/sheetwrite/pull/2381) [`f522ca7`](https://github.com/chh-ay/sheetwrite/commit/f522ca7d232367a54a63a0139d754d1192e8c058) Thanks [@chh-ay](https://github.com/chh-ay)! - Keys pressed on a sheet tab no longer act on the cells as well. Delete on the tab of an empty sheet removed the sheet and also cleared the active cell of the sheet that showed next. The arrow keys, Enter and Tab also moved the active cell, and Space or a character opened the cell's editor. Shortcuts such as Ctrl+Z still work there.

- [#2431](https://github.com/chh-ay/sheetwrite/pull/2431) [`b331855`](https://github.com/chh-ay/sheetwrite/commit/b331855d2fb27fabec562c6a1f3bea2117dd9513) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX files open when they name the sheet's last row and last column without content there. LibreOffice writes such a file after you delete a row and a column in a workbook from Excel; the import refused it with `maxLogicalCellsPerSheet`. A rule or a list on a whole column, together with a format or width for all columns, opens too.
  
  A sheet with all 1,048,576 rows has room for 4,095 columns. Widths, formats and rules of empty cells past that are left out, and `onWarning` says so. Protected ranges keep their place before all of these; if one still needs more cells than a sheet has, `onWarning` names it.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - On a sheet with a data source, rows that arrive late no longer undo newer edits:
  
  - Formats, cleared formats and cut cells stay when an answer arrives that was asked for before them. Values already did.
  - When someone else types into a cell that this grid hasn't loaded yet, the cell also gets its format as soon as its rows arrive. It stayed without one before.

- [#2376](https://github.com/chh-ay/sheetwrite/pull/2376) [`9c37f7a`](https://github.com/chh-ay/sheetwrite/commit/9c37f7a4f7f0319fac8386df013ef44ab92cf4aa) Thanks [@chh-ay](https://github.com/chh-ay)! - A link whose cells aren't in the workbook any more says so when a user follows it. Ctrl+click and a tap did nothing before, and Open Hyperlink showed a technical error. `grid.activateHyperlink()` throws as before.

- [#2329](https://github.com/chh-ay/sheetwrite/pull/2329) [`a4b7f73`](https://github.com/chh-ay/sheetwrite/commit/a4b7f7384a2ab01ce0e01d4003b7eecd32177e55) Thanks [@chh-ay](https://github.com/chh-ay)! - Fewer things stop an array formula from spilling, and changes to notes, links, merged cells and protected ranges are faster:
  
  - Data validation and protected ranges no longer stop an array formula from spilling. Both showed `#SPILL!`, where Excel shows the values.
  - An array formula in a merged cell shows `#SPILL!` now, as in Excel.
  - Adding many notes, links, merged cells or protected ranges one after the other no longer gets slower with each one.
  - A new merge calculates only the array formulas again that it touches, not every formula of its sheet.

- [#2446](https://github.com/chh-ay/sheetwrite/pull/2446) [`1b8485b`](https://github.com/chh-ay/sheetwrite/commit/1b8485bb267b9b6ab0d18f61256d5a1280742587) Thanks [@chh-ay](https://github.com/chh-ay)! - Number formats read the character behind `_` and `*` as Excel does, also when it is `;`, `"` or `\`. `=TEXT(-5,"0_;;-0")` is `-5`; before, it was empty, as the first `;` ended a section.
  
  A color, a language or a currency inside quotes is plain text. `"[Red]"0` shows `[Red]5` and no longer colors the cell.
  
  In a date format, the character behind `_` or `*` no longer decides whether `m` is a month or minutes: `mm_s` shows the month.
  
  A format that is only a condition shows other numbers as an error, as Excel does: `=TEXT(3,"[>5]")` is `#VALUE!`; before, it was `3`. In a cell, such a number fills the cell with `#`. With a character beside the condition, only that is shown: `=TEXT(7,"-[>5]")` is `-`. With a second section, the minus sign goes: `=TEXT(-5,"[<0];0.0")` is `5`, and before it was `-5`. A text section doesn't count as one: `=TEXT(-5,"[<0]0;@")` is `-5`, and before it was `5`.
  
  Find finds every cell that is filled with `#`, also when the format itself has no `#`.
  
  A very long format code no longer stops the page: 4,000 each of `/` and `[s]` took 8.6 seconds.

- [#2338](https://github.com/chh-ay/sheetwrite/pull/2338) [`d1f00cc`](https://github.com/chh-ay/sheetwrite/commit/d1f00cc08e658640f7447df315023d3f552c6679) Thanks [@chh-ay](https://github.com/chh-ay)! - Merged cells below or across hidden and filtered rows show as one cell again. They showed as single cells, with the text cut off at the first one, and a click chose only one of them. When their first row or column is hidden, their text shows in the part that is left, as in Excel.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - - A cell that blocks a spill can be cut or dragged away. `=SEQUENCE(5)` in A1 with a value in A3 shows `#SPILL!`; moving A3 to D3 was refused, and now A1 spills, as in Excel.
  - When another client sorts rows, or moves rows, columns or cells, in a sheet that is still loading, the rows that are not loaded here stay "loading" and are requested again. They used to turn into blank cells, which the next sort here could save over your data.
  - `moveCells` on the engine checks its limit of unsaved cells for both blocks before it changes anything.

- [#2361](https://github.com/chh-ay/sheetwrite/pull/2361) [`423bc3a`](https://github.com/chh-ay/sheetwrite/commit/423bc3aa67417eea43cf87311293d60c7faa271c) Thanks [@chh-ay](https://github.com/chh-ay)! - The three dots that resize the name box have room of their own between the name box and the formula bar, as in Excel. They are easier to grab and get a background under the pointer.

- [#2416](https://github.com/chh-ay/sheetwrite/pull/2416) [`d56431c`](https://github.com/chh-ay/sheetwrite/commit/d56431cc4ead81df586e54707b8c2bc7e281a30a) Thanks [@chh-ay](https://github.com/chh-ay)! - Two spellings are the same name where they are in Excel. For tables, columns and defined names, `Maße` and `Masse` are one name now, and `µm` with the Greek letter is another name than with the micro sign. For sheets only the letter case is ignored. A sheet's name stays as it was typed, so a workbook with two sheets `Café`, one with `é` as two characters, keeps both.
  
  `LET` takes names with letters of every script, as `LAMBDA` already did: `=LET(größe,2,größe+1)` gives 3. In both, only the letter case is ignored, so `größe` and `GRÖSSE` are two names there. A name in `LET` with a dot is refused, as in Excel.
  
  Names can also contain the marks that some scripts need, for example `តម្លៃ`, `मूल्य` and Thai words with a tone mark. Emoji are allowed, too, and symbols such as `€` after the first character. This holds for names in formulas, defined names and tables.
  
  A name stays as it was typed or saved. Until now, a table's name with accents as separate characters was changed, and a workbook with such a column or defined name was refused.

- [#2253](https://github.com/chh-ay/sheetwrite/pull/2253) [`16679b4`](https://github.com/chh-ay/sheetwrite/commit/16679b4675f4a7828bef2bbe567717d05fc1efcc) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks with many defined names open much faster, because a workbook's names are set in one step and a changed name recalculates only what uses it.
  
  - **A workbook with a name that can't be used** still doesn't load, and the error now says why: the name isn't allowed, a table has it, its formula doesn't parse, or its sheet or range is missing.
  - **Undoing the removal of a sheet** also brings back the formulas and names that read a name through it, such as `=Plan!Rate`. They stayed `#REF!` before, until the workbook was opened again.
  - **Breaking in `@sheetwrite/wasm`:** `CellStore.setNames` replaces `setNamedFormula` and `setNamedRange`. It takes one name or many and returns the ones it left out, each with a reason:
  
    ```ts
    // before
    store.setNamedFormula("Rate", -1, "=0.2");
    store.setNamedRange("Prices", -1, sheet, 0, 0, 9, 0);
    // now
    store.setNames(["Rate", "=0.2", "Prices", ""], Int32Array.of(-1, -1, 0, 0, 0, 0, -1, sheet, 0, 0, 9, 0));
    ```

- [#2497](https://github.com/chh-ay/sheetwrite/pull/2497) [`cb28a25`](https://github.com/chh-ay/sheetwrite/commit/cb28a25761fdb134933cc324f9e3320f0ba7b29f) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved XLSX file keeps defined names that are spelled like a function. `=MAX(Rate,1)` with a name `Rate` was written as if `Rate` were the function RATE, and Excel showed `#VALUE!` without a message. Files that were saved like that open correctly in Sheetwrite; save them again to repair them for Excel.
  
  If you call the engine yourself: `exportXlsxFormulas` takes the workbook's defined names after the table, as a list (`[]` without names), and `formulasForXlsxExport` takes them as `definedNames`.

- [#2416](https://github.com/chh-ay/sheetwrite/pull/2416) [`d56431c`](https://github.com/chh-ay/sheetwrite/commit/d56431cc4ead81df586e54707b8c2bc7e281a30a) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional formats color the cells that Excel colors. **Some sheets will look different:**
  
  - **"Less than 50" and "equal to 0"** color blank cells, too, because a blank cell counts as 0.
  - **"Greater than" a number** also colors texts, `TRUE` and `FALSE`, which come after all numbers.
  - **"Equal to" a text** ignores upper and lower case.
  - **"Contains"** knows the wildcards `*` and `?`, and looks at the value of a cell, not at what it shows. In a cell with the date 2026-02-12, it finds `46` (from the number 46065) and not `2026`.
  - **"Duplicate values"** counts as `COUNTIF` does: the number 5 and the text "5" are duplicates, and so are `ß` and `ss`. Two equal errors are duplicates, too, and a formula that gives `""` is one if the range has blank cells. Unlike in `COUNTIF`, a text such as `>1` is only that text.
  - **"No blanks"** colors errors, too.
  - One format that can't be applied, such as one that compares with a text of 9,000 characters, no longer keeps the sheet from being drawn. It is left out with a warning in the console.
  
  In an edit of `Workbook`, everyone can change or remove a protected range without a permission; its cells stay closed until then. The guide on validation and protection says so, too.
  
  `CellStore` no longer has `setConditionalRules`, `openMerges` and `openNotes`, and `mergesOnTables` is gone. The engine's `Workbook` adds, changes and removes notes, links, merged cells, rules and conditional formats as edits. The grid doesn't use these edits yet.

- [#2364](https://github.com/chh-ay/sheetwrite/pull/2364) [`4292d82`](https://github.com/chh-ay/sheetwrite/commit/4292d82d8d4565ff868e08e92c57ad4d32bddc43) Thanks [@chh-ay](https://github.com/chh-ay)! - The outline of the active cell ends at its own edge when the column to its right is hidden. It ran on to the end of the sheet.

- [#2228](https://github.com/chh-ay/sheetwrite/pull/2228) [`02aee12`](https://github.com/chh-ay/sheetwrite/commit/02aee1276a1993c35d23454cd6dead0e6b4359bd) Thanks [@chh-ay](https://github.com/chh-ay)! - **Merges that overlap don't stop a workbook from opening any more.** Before, it was refused with "Merged regions may not overlap". Now the first of the merges stays, each later one that overlaps a merge that stays is left out, and no cell loses its content. `validateWorkbookSnapshot` names the merges it left out in `repairs`, and opening the file logs them.
  
  Reading and writing an `.xlsx` file work the same way: a merge that overlaps is left out, and `onWarning` names it. Before, the whole file was refused. Exporting a snapshot whose table had one row left for its header and its totals now warns about the corrected table too.
  
  An edit that would make merges overlap is still refused.

- [#2246](https://github.com/chh-ay/sheetwrite/pull/2246) [`a3d3022`](https://github.com/chh-ay/sheetwrite/commit/a3d3022728eb372b715e8155d282ccf9e1d27f84) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking in `@sheetwrite/wasm`:** `CellStore.pagedDirtyCoordinates` is gone. `plannedUnsavedCells` says whether the unsaved cells of a transaction fit.

- [#2397](https://github.com/chh-ay/sheetwrite/pull/2397) [`0dac100`](https://github.com/chh-ay/sheetwrite/commit/0dac100ae8ad8737e90e55b3bbff8290b6ed577f) Thanks [@chh-ay](https://github.com/chh-ay)! - A number typed over a cell in a percent format is a percentage, as in Excel: `7` is 7%, where it was 700%. The editor adds the `%` behind the caret with the first digit, so you see it before Enter. `0.5` is 0.5%, and `.5` stays 50%, also as in Excel. A pasted `7`, or one typed after F2 or in the formula bar, still means 700%.
  
  In a cell with a number format, `1/2%` is read as half a percent.

- [#2478](https://github.com/chh-ay/sheetwrite/pull/2478) [`b23d5bd`](https://github.com/chh-ay/sheetwrite/commit/b23d5bd17aa78d2601b34bffabf72d5ed83cdff1) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot table over the data model no longer shows "(blank)" twice after an edit. It happened when the last row of an item got a blank value, in a pivot with fields of two tables on its rows and columns and only measures as values. The totals were right.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts over a pivot, dashboard pivots and their XLSX export now find the value field of every cell when the pivot has several values before its column field or on rows. Before, a chart limited to one value could plot another value's columns, and cells could show another value's number format. Blank lines after items and a field's own subtotals no longer add points to such a chart.

- [#2477](https://github.com/chh-ay/sheetwrite/pull/2477) [`91e3644`](https://github.com/chh-ay/sheetwrite/commit/91e364426650c3b24bb8ec102d2c8f9aa78c5723) Thanks [@chh-ay](https://github.com/chh-ay)! - An entry no longer stops the engine when it takes the last row away from an item of a pivot table over the data model. It happened when every value of the pivot is a measure and the pivot also has a "(blank)" item: the entry wasn't made, and the undo list was lost.

- [#2162](https://github.com/chh-ay/sheetwrite/pull/2162) [`decbec3`](https://github.com/chh-ay/sheetwrite/commit/decbec30aba955af8858061de6d816906eabb841) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables order "(blank)" and pick Top 10 items as Excel does, and an edited pivot shows the same as a new one. "(blank)" is first when a field is sorted Z to A, and follows its value in a sort by value; Running Total and Difference From count in the order shown. Top 10 by items keeps every item tied with the last one. The caption of a report filter changes with the filter. Editing a source row in the same change as a filter could stop the engine, and the source of a pivot with a Top 10 filter used more memory with every edit.

- [#2316](https://github.com/chh-ay/sheetwrite/pull/2316) [`c1e1942`](https://github.com/chh-ay/sheetwrite/commit/c1e194272811c94ebf26b1a3f62a5dee5fc10ee9) Thanks [@chh-ay](https://github.com/chh-ay)! - Editors explain `Column`, `Sheet`, `ProtectedRange` and the `data` option in plainer words: what a column's `key` and `header` do, that the first column is `col` 0, and that locked ranges hold in the browser only.

- [#2421](https://github.com/chh-ay/sheetwrite/pull/2421) [`7543c26`](https://github.com/chh-ay/sheetwrite/commit/7543c269b93e921efd0f572e22e69295932cc61c) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import and export report more of what differs from Excel:
  
  - A query that joins a missing query, or that has a step which can't run, exports as an error with the reason. Before, the export left out the join, so Excel showed rows that the join would have removed.
  - Import names a type conversion that Excel does in another way in `losses`, as the export already did. For example, Excel reads the text `1,234.50` as a number, and Sheetwrite gives a conversion error.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - A name read through a sheet, such as `=Plan!Rate`, now follows its sheet as `=Plan!A1` does.
  
  - **A formula typed before its sheet exists** calculates as soon as a sheet is added or gets that name. `=Late!Rate` stayed `#REF!` before.
  - **Renaming a sheet** also updates `=Plan!Rate` while `Rate` isn't defined yet, and keeps the name as you typed it.
  - **Undoing an added or renamed sheet** gives back every formula as it was. A formula that was waiting for the sheet turned into `=#REF!` or got another sheet's name before.
  - **`=INDIRECT("Late!B2")`** calculates when `Late` is added as the last sheet. It stayed `#REF!` before, until the next edit that recalculates it.
  - **`IFERROR` works around a missing sheet:** `=IFERROR(Late!A1,0)` is `0`, no longer `#REF!`.
  
  `CellStore.formulasAwaitingSheet` in `@sheetwrite/wasm` lists the formulas that wait for a sheet of a given name.

- [#2382](https://github.com/chh-ay/sheetwrite/pull/2382) [`c14ea03`](https://github.com/chh-ay/sheetwrite/commit/c14ea0319adaa16ede2568fd855eed8aaf81f3ab) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.refresh()` paints a custom renderer again when what it draws has changed but no cell has, as its description says. The grid kept its last picture until something else changed.

- [#2253](https://github.com/chh-ay/sheetwrite/pull/2253) [`16679b4`](https://github.com/chh-ay/sheetwrite/commit/16679b4675f4a7828bef2bbe567717d05fc1efcc) Thanks [@chh-ay](https://github.com/chh-ay)! - On a sheet with a data source, an edit that is refused near the limit of unsaved cells leaves the sheet as it was. Before, rows that the edit had removed could stay blank, with the error "Transaction rollback failed". Moved rows and columns now count towards the limit, and a cut that inserts cells is no longer refused although it fits. If an edit can be neither finished nor taken back, its grid now reports `engine-failed` and stops, instead of going on with half an edit; other grids go on.

- [#2230](https://github.com/chh-ay/sheetwrite/pull/2230) [`0358ba6`](https://github.com/chh-ay/sheetwrite/commit/0358ba65db51f2b4e588a0c76771de9380bd8ebc) Thanks [@chh-ay](https://github.com/chh-ay)! - **Rows from a server:** after someone inserted rows and then sorted or cut cells across them, the changed cells counted as unsaved forever, even once the server had confirmed the edit. They stayed in memory and used up the limit for unsaved cells. They now count as saved.

- [#2303](https://github.com/chh-ay/sheetwrite/pull/2303) [`6611e20`](https://github.com/chh-ay/sheetwrite/commit/6611e20c912951da6021b08b6c11d0cbd11ca65e) Thanks [@chh-ay](https://github.com/chh-ay)! - `COUNTIF`, `COUNTIFS`, `SUMIF` and `SUMIFS` with a number as the criterion recalculate faster over short ranges. Which numbers count as equal at 15 digits is now worked out only when a cell comes that close. Numbers below 1E-294 equal themselves: `=COUNTIF(A1:A3,4E-308)` could show 0 although a cell held that number.

- [#2494](https://github.com/chh-ay/sheetwrite/pull/2494) [`597600e`](https://github.com/chh-ay/sheetwrite/commit/597600e804aa9d6127f518a74705eae524f4fad4) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening and saving an `.xlsx` file keeps the sort that was made with a sheet's filter buttons. Excel stores it inside the filter, and it was dropped without a warning. It follows inserted and deleted rows and columns. A sort that can't be read, or whose key column was moved away, is reported.

- [#2468](https://github.com/chh-ay/sheetwrite/pull/2468) [`89431ff`](https://github.com/chh-ay/sheetwrite/commit/89431ffd090669803062a18160e867b0ebf3113d) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting whole rows, the whole sheet or any selection that reaches past the sheet's last column now sorts the rows. Before, nothing happened and no message said why. In a sheet with a data source, the sort no longer waits for columns that the sheet doesn't have.

- [#2298](https://github.com/chh-ay/sheetwrite/pull/2298) [`4b27b1b`](https://github.com/chh-ay/sheetwrite/commit/4b27b1b5932528141f2365d90a3f1ae16cb43185) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas beside spilled arrays always show the current value:
  
  - A formula that reads an array showing `#SPILL!` follows it when the array gets room or loses it. It could keep the old value after an edit, after undo and after opening the workbook.
  - Arrays whose size depends on the cells of other arrays, also through `OFFSET` and `INDIRECT`, are right after one calculation. Some showed old values or `#VALUE!` until the next edit. An edit in 2,000 rows of such arrays takes milliseconds instead of tenths of a second.
  - A formula that uses one cell of a range, as `INDEX` does, no longer counts as a circular reference and shows 0 when another cell of that range reads it.
  - In a circular reference through the cells of an array, the array keeps its values and the formula that closes the loop shows 0, as in Excel. With iterative calculation on, such a loop iterates.

- [#2453](https://github.com/chh-ay/sheetwrite/pull/2453) [`5a4f6a3`](https://github.com/chh-ay/sheetwrite/commit/5a4f6a380977db6ee1e4395f71b479e8f0e9b199) Thanks [@chh-ay](https://github.com/chh-ay)! - Rows that haven't loaded yet no longer turn blank when a stored move or sort is made again after a reload. They fill in when their page arrives.
  
  When somebody else's edit is refused after it has moved rows or columns, the sheet has its values and formulas back: the right cells are still waiting for their page, and your own formulas keep their references instead of showing `#REF!`.
  
  In a sheet without `mode: "paged"`, rows that somebody sorts while they load no longer stay blank, and neither do those that are sorted or cut together with a typed cell.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - **A workbook without a grid no longer waits forever for a formula's value.** When code in a browser or worker opened a `SheetwriteStore` and kept only a promise or an event of it, the store could be removed from memory while the formula's code was still loading, so its `change` event never came. The store now stays until the code has arrived. Grids were never affected.

- [#2480](https://github.com/chh-ay/sheetwrite/pull/2480) [`9ca7489`](https://github.com/chh-ay/sheetwrite/commit/9ca74892b9d38107b65b3d0821ef121828893269) Thanks [@chh-ay](https://github.com/chh-ay)! - A table stays when its last rows are deleted by several people, each of whom deleted only some of them. It keeps its header, its name and its pivot tables, and the document opens again. Before, the table disappeared, and a saved document with a pivot table over it couldn't be opened any more.
  
  - A formula such as `=SUM(Sales[Amount])` keeps the table's name. While the table has no row, it counts as one blank row, as in Excel: the sum is 0.
  - Every table in Excel has a row for data, so an XLSX file gives it the empty row below the header. If that row isn't empty, or the table has a totals row, the table is left out of the file, and a warning names it.
  - A document with a pivot table whose source table is gone opens now, and the pivot table shows that it has no source.
  - Undoing the deletion of a whole table also gives a pivot table on the same sheet its source back.

- [#2197](https://github.com/chh-ay/sheetwrite/pull/2197) [`5401232`](https://github.com/chh-ay/sheetwrite/commit/5401232d962a3fffacdea7b291c5b1053fa6cbee) Thanks [@chh-ay](https://github.com/chh-ay)! - On a touch screen, a tap anywhere on a row number or column letter selects that row or column. Taps on the first two rows and on column A reached the freeze bar instead, and a tap near a header's edge started a resize. The freeze bar still drags from its own line, and a swipe over the row numbers no longer moves it by accident.
  
  A double tap or double-click on a row number no longer opens that row's first cell for editing.
  
  On a right-to-left page, the status line no longer grows past the page's edge and makes it scroll sideways, and the active sheet tab's "···" button no longer covers the sheet's name.

- [#2385](https://github.com/chh-ay/sheetwrite/pull/2385) [`b976200`](https://github.com/chh-ay/sheetwrite/commit/b976200e66a0f4174d440bd4916300e54edfbdae) Thanks [@chh-ay](https://github.com/chh-ay)! - `TEXT` shows month and day names in the language that a date code names, as Excel does: `=TEXT(45000,"[$-407]mmmm")` is `März`, no longer `March`. German, French and English are known.
  
  A code can name a language without a region, in `TEXT` and in the format of a cell: `[$-7]mmmm` shows German names. Before, a cell showed them in the language of its column.
  
  A column whose `numberLocale` is no language no longer makes numbers of other columns show in US English.
  
  A grid with numbers shows its first values a little sooner. It no longer prepares four languages before the first number.

- [#2362](https://github.com/chh-ay/sheetwrite/pull/2362) [`5a041ae`](https://github.com/chh-ay/sheetwrite/commit/5a041aef13c3ff30b1fbaddef39816d30b860633) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell with text shows the text part of its number format, as in Excel: `npm` in `@" x"` shows `npm x`, and in `0;-0;0;` it shows nothing. Before, the grid showed the text as typed.

- [#2372](https://github.com/chh-ay/sheetwrite/pull/2372) [`14cc725`](https://github.com/chh-ay/sheetwrite/commit/14cc725ca55a966c192ce91587945300ed6a1dbb) Thanks [@chh-ay](https://github.com/chh-ay)! - A timeline's Time Level opens the same list as every other choice in the grid, instead of the browser's own. After a choice, the keyboard stays on it.
  
  In Safari, a click on any of the grid's lists gives it the keyboard, so arrow keys and typing work at once.

- [#2140](https://github.com/chh-ay/sheetwrite/pull/2140) [`e08690a`](https://github.com/chh-ay/sheetwrite/commit/e08690a22923d31b7c2b4acbdd1bcb1cddb85cc0) Thanks [@chh-ay](https://github.com/chh-ay)! - The toolbar decides in one step which commands move into "More commands". It measured the row again after each one, so a narrow toolbar laid the page out up to 90 times whenever it was built or resized.
  
  `setConfig` keeps the toolbar when only settings change that it does not show: `contextMenu`, `tabs`, `paste`, `autoComplete` and `generateGetPivotData`. A component that writes such a setting inline no longer rebuilds the toolbar on every render.

- [#2127](https://github.com/chh-ay/sheetwrite/pull/2127) [`3ca21e1`](https://github.com/chh-ay/sheetwrite/commit/3ca21e185049ce810f17165aa7ee321d23655953) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel opens exported workbooks with these tables, which it refused before:
  
  - a table whose Total Row was changed, for example with another formula, or with other text in place of "Total";
  - a table with a line break in a header or in the text of its Total Row.
  
  Workbooks with a text of more than 255 characters in a Total Row can now be imported.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo brings back a formula that names a sheet you hadn't added yet exactly as it was. When someone else renamed that sheet or inserted rows in it, `=Late!A1` came back as `=Final!A1` or `=Late!A2`.

- [#2253](https://github.com/chh-ay/sheetwrite/pull/2253) [`16679b4`](https://github.com/chh-ay/sheetwrite/commit/16679b4675f4a7828bef2bbe567717d05fc1efcc) Thanks [@chh-ay](https://github.com/chh-ay)! - When undo has to wait for a cell that someone else filled, the message now names the first such cell from the top.

- [#2228](https://github.com/chh-ay/sheetwrite/pull/2228) [`02aee12`](https://github.com/chh-ay/sheetwrite/commit/02aee1276a1993c35d23454cd6dead0e6b4359bd) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo follow someone else's row and column edits for settings too. You hid row 5, someone else deleted row 1, and your undo left the row hidden. Now undo finds hidden rows, row heights, row groups, frozen rows and columns, filters, conditional formats, data validation and range names where they are by then. Before, it left them out without saying so.

- [#2164](https://github.com/chh-ay/sheetwrite/pull/2164) [`abab42b`](https://github.com/chh-ay/sheetwrite/commit/abab42b4558b9083e032dd581a3b63b16b71660a) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo no longer bring back a formula that reads the wrong cells after someone else inserts or deletes rows or columns. After you cleared `=B8*2` and someone else inserted a row above row 8, undo brought back `=B8*2`; it now brings back `=B9*2`, as the formula would read if you had never cleared it. This also covers pasted formulas, deleted sheets and deleted defined names, and a sheet that someone else renames.
  
  `@sheetwrite/wasm` has `formulaAfterEdit` in place of `shiftFormulaAxis`, `moveFormulaAxis` and `moveFormulaCells`. It takes the edit as one array of numbers and also follows references that name the edited sheet. `renameFormulaSheet` is new.

- [#2230](https://github.com/chh-ay/sheetwrite/pull/2230) [`0358ba6`](https://github.com/chh-ay/sheetwrite/commit/0358ba65db51f2b4e588a0c76771de9380bd8ebc) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo of a sort works when the sort freed the way for an array. A value stood in the way of `=SEQUENCE(3)`, and you sorted it away. Undo was then refused, because the array had filled its cells. The same goes for redo, when someone else's array lies across the sorted cells by then, and for a sort by someone else that cuts through an array in your copy.

- [#2400](https://github.com/chh-ay/sheetwrite/pull/2400) [`d80761c`](https://github.com/chh-ay/sheetwrite/commit/d80761cb3308406486de74d40bdc1027286f6fcf) Thanks [@chh-ay](https://github.com/chh-ay)! - In a sheet with a `datasource` and dense storage (the default), an edit that your server hadn't saved yet was lost when somebody looked at another sheet and came back, or inserted or deleted a row. The grid asked for all rows again, and the server's old values replaced the edit. Now it asks only for rows that it doesn't have.
  
  So looking at another sheet or inserting a row no longer brings fresh rows from your server for those that are there. `refresh()` still asks again for rows that failed to load.

- [#2328](https://github.com/chh-ay/sheetwrite/pull/2328) [`9a79c2a`](https://github.com/chh-ay/sheetwrite/commit/9a79c2a4fe4934df898165dfff1d1a2874b221b3) Thanks [@chh-ay](https://github.com/chh-ay)! - A page scrolls on when the pointer is over a chart, picture or slicer whose sheet cannot scroll any further. The object kept every turn of the wheel, so a page with a chart in it stopped there.
  
  A spreadsheet adds empty columns only for the width that its own columns leave free. A sheet whose columns fill the element exactly no longer scrolls sideways into empty columns, and one with many narrow columns is filled up to the edge.

- [#2201](https://github.com/chh-ay/sheetwrite/pull/2201) [`27742d1`](https://github.com/chh-ay/sheetwrite/commit/27742d1a52dac9f612f937574237b57faf76fd80) Thanks [@chh-ay](https://github.com/chh-ay)! - `getDataWindow`, `getVisibleWindow` and `getClipboardWindow` read a column outside the sheet, such as `-1`, as empty on a paged sheet too. There it stopped the engine, and every later call on the workbook failed.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine reads the cells and formulas of an `.xlsx` file. Some files read differently, mostly as Excel reads them:
  
  - The cells of a shared formula all use the text of its first cell.
  - Of two array formulas that need the same cells, the first one spills; the other cells keep the values saved in the file.
  - A file with a table that has the name of a defined name is refused. Before, the table was dropped.
  - Times and durations in a workbook with 1904 dates no longer move by four years.
  
  A refused file now names the part and the byte where reading stopped. The limits `maxXmlElements` and `maxXmlTextBytes` no longer count the cells of a worksheet; `maxCells` still does.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening an `.xlsx` file that needs more memory than the engine has left is refused with a `resource-limit` error that says so. Open workbooks stay as they are, with their unsaved edits. Before, the open failed with an internal message, and later edits could fail too.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot table whose source is no longer in the file no longer keeps the whole `.xlsx` file from opening. On a worksheet the pivot is left out, its cells keep their values, and `onWarning` names it. On a dashboard it shows `#REF!`.
  
  Deleting the table that a pivot with measures reads works again: the pivot shows `#REF!`, and undo brings it back.
  
  When the engine refuses a workbook, the error gives the engine's reason. Before, some errors blamed the cell limit instead.
- Updated dependencies: @sheetwrite/wasm@0.9.0

## 0.8.1

### Patch Changes

- [#2092](https://github.com/chh-ay/sheetwrite/pull/2092) [`7d106c9`](https://github.com/chh-ay/sheetwrite/commit/7d106c93d469ce49c04c49cd92e4a966c4864280) Thanks [@chh-ay](https://github.com/chh-ay)! - Menus, dialogs, panes, notices and the Find and Replace bar now move as they open and close. A menu grows out of the button or cell it opened from and shrinks back into it, a dialog grows from the control that opened it, a pane slides in from its edge, and a notice rises into place. Only opacity, position and scale change, for 100 ms; each surface takes clicks and keys from its first frame, and a closing one lets the next action through at once. With reduced motion turned on in the system settings, everything opens and closes without moving. The existing `--sheetwrite-duration-*` and `--sheetwrite-ease-*` tokens set the timing.

- [#2058](https://github.com/chh-ay/sheetwrite/pull/2058) [`a7d99fc`](https://github.com/chh-ay/sheetwrite/commit/a7d99fcee6720cf0a0e2f805f21c697c36b92fb7) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid starts and writes faster. Measured with the cold-start benchmark (2,000 rows, 600 locked rows, two dropdown columns; medians of 15 rounds on one Linux laptop):
  
  - The grid shows its values without a fading cover; the sheet tabs appear on the next frame. The loading skeleton, or an adapter's fallback, goes in the frame that shows the values, so the sheet looks ready at 133 ms instead of 284 ms, and `createGrid` takes 30 ms instead of 38 ms. The tab bar of a one-sheet workbook keeps its height meanwhile, so nothing moves, and a pointer or focus that reaches the grid sooner fills it at once; a workbook with several sheets still shows its tabs with its first frame.
  - Cells set in one transaction go to the engine together, and a write is checked only against the protected ranges on its rows. 3,000 cells in one `applyTransaction` take 33 ms instead of 79 ms, and 3,000 separate calls 59 ms instead of 84 ms.
  - Writes stay as fast after many `setValidationRule` and `setProtectedRange` calls: the same 3,000-cell write takes 30 ms instead of 176 ms there.

- [`163016d`](https://github.com/chh-ay/sheetwrite/commit/163016d94f8ff881c75bae31c5bd4747e2f5b979) Thanks [@BunHab](https://github.com/BunHab)! - The doc comments of `ChangeEvent.changes` and `Store.setDetailedChangeCapture` name the operations that add their cells to `changes` only while detailed change capture is on: `setBlock`, `restoreBlock`, `clearRange`, `moveCells`, `moveRows`, `moveColumns` and `permuteRows`. They also say when capture is on by default: when the grid has a row bridge.

- [#2081](https://github.com/chh-ay/sheetwrite/pull/2081) [`87c90be`](https://github.com/chh-ay/sheetwrite/commit/87c90befe13b2800c11ad446c2d5da5589da8a72) Thanks [@chh-ay](https://github.com/chh-ay)! - Dialogs are at most 560 px wide, Format Cells, the Conditional Formatting Rules Manager, Sort, Keyboard shortcuts and Recommended PivotTables included, and their parts are spaced by role: a label sits 4 px over its field, fields are 12 px apart and sections 24 px. The Rules Manager's Move Up and Move Down are arrow buttons, as in Excel, so its buttons stay on one row. Format Cells' Sample is framed as the lists beside it instead of filled grey.

- [#2061](https://github.com/chh-ay/sheetwrite/pull/2061) [`33afa23`](https://github.com/chh-ay/sheetwrite/commit/33afa23c4b193d88499918cac9f5d49ebf7e4308) Thanks [@chh-ay](https://github.com/chh-ay)! - `EUROCONVERT` survives a round trip with Excel. An Excel file calls it through a link to the Euro Currency Tools add-in; import reads those calls as plain `EUROCONVERT` formulas, and export writes the add-in link back so Excel calculates them with the add-in loaded. `FILTERXML` no longer counts as a function that reads external data, so a formula that uses it on cell text stays live.

- [#2072](https://github.com/chh-ay/sheetwrite/pull/2072) [`abac0f5`](https://github.com/chh-ay/sheetwrite/commit/abac0f55c0508416c98e8bd3006d2ff2f1c203f7) Thanks [@chh-ay](https://github.com/chh-ay)! - Circular references work as in Excel while iterative calculation is off:
  
  - A formula that reads its own cell, directly or through other formulas, shows 0 instead of `#CYCLE!`, and so does every formula that reads it, also one entered later: with `A1` = `=A1+1`, `=LEN(A1)` shows 0. An edit that breaks the loop calculates them again. `#CYCLE!` is gone from the error values, and `REF_CYCLE` from `@sheetwrite/core`.
  - An XLSX file keeps the values Excel saved for a loop and the formulas that read it, as Excel shows them when it opens the file, until an edit reaches the loop. Turning iteration off also keeps the values a loop shows. The new `saved` field of a snapshot cell holds a formula's saved value.
  - `store.circularReferences()` lists each loop's cells. The grid's `circular-reference` event reports an edit that closes a new loop, and `grid.getCircularReference()` returns the cell the spreadsheet shell's status bar names, as in "Circular References: A1". The first edit that closes a loop opens a warning, once, as in Excel.
  - A pivot table whose output keeps changing its own source keeps its last output instead of showing `#CYCLE!`.

- [#2078](https://github.com/chh-ay/sheetwrite/pull/2078) [`ce8978c`](https://github.com/chh-ay/sheetwrite/commit/ce8978c3e8621fd4c371150f6da5cd0d64aa65f6) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history's change cards show their kind in the colour of their title (green for Added, red for Removed, the accent for Changed) instead of a coloured start edge, and the Changes heading and its Compare with field stay at the top of the panel while the cards scroll under them. A `.sheetwrite-card` with `data-tone` tints its surface instead of drawing a coloured start edge; cell notes keep their amber edge. The new `--sheetwrite-color-text-success` token is the success colour for text. Chips (`.sheetwrite-chip`), the Keyboard shortcuts keys and the progress bar of a grid without the status bar take the control and overlay corners instead of round pill ends, and a key the browser keeps is dimmed instead of struck through.

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.

- [#2085](https://github.com/chh-ay/sheetwrite/pull/2085) [`c72e152`](https://github.com/chh-ay/sheetwrite/commit/c72e152f66d94f5fc39d91622acb240b0d7612be) Thanks [@chh-ay](https://github.com/chh-ay)! - Task panes (Name Manager, Format Chart, Data Model, Explain Formula, Version history and the others) put 16 px around their content, 12 px between fields and 24 px between sections, with no line between sections. A pane's header sits on the pane's own surface over one divider instead of a grey band, its title at a dialog title's size and weight in the full text colour, and a pane's inline question is tinted without a border. Name Manager's note keeps only what a user needs: references without $ signs are relative to cell A1.

- [#2053](https://github.com/chh-ay/sheetwrite/pull/2053) [`c3762a6`](https://github.com/chh-ay/sheetwrite/commit/c3762a6c3ba77ead3e0b6c44899f4c8f31b3f89a) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTable Fields lists each level of a grouped date field as its own field, as Excel does: a date grouped by days and months shows `Days (OrderDate)` and `Months (OrderDate)` beside `OrderDate`, and each can be ticked, dragged, moved with its menu or removed on its own, Report Filter included. Grouping a date field, from the Grouping dialog or the new Group… entry of a date field's menu in the field list, names the levels as Excel does and keeps the date field itself in the list.
  
  A selected chart's buttons (Chart Elements, and Edit chart on touch screens) sit just outside the chart's right edge, as in Excel, or outside another edge when the sheet shows no room there. They no longer cover a PivotChart's field buttons, legend or title. When a chart leaves no room around it, they sit in its top row beside the field buttons, or under that row on a narrow screen. A PivotChart's field buttons stay on the part of the chart the sheet shows, so a chart that runs past the edge of the screen keeps them whole.
  
  Dragging a chart, slicer or picture onto the blank columns past a sheet's last column moves it there instead of leaving it where it was.

- [#2095](https://github.com/chh-ay/sheetwrite/pull/2095) [`301b181`](https://github.com/chh-ay/sheetwrite/commit/301b181776d844ee9906db4133490e6cb713b02c) Thanks [@chh-ay](https://github.com/chh-ay)! - The sheet tab menu opens with no row highlighted when you right-click a tab or click its ⋯, and on its first row from the keyboard (Shift+F10, the menu key, Enter or Space), as in Excel. Value Field Settings, Field Settings and PivotTable Options set their tabs a group apart from the name fields above them, as the other dialogs do. In the PivotTable Fields pane the four areas sit under the field list with space instead of a rule, their entries are 4 px apart with a fill and no border of their own, and a measure's kind is plain secondary text. PivotChart field buttons have a border on the chart's surface, not a grey fill as well. A sheet tab bar with a single sheet no longer shows scroll arrows, so a long sheet name keeps their room. On a phone, the status bar's Ready takes no room, so the sheet tabs beside it keep the active sheet's whole name.

- [#2087](https://github.com/chh-ay/sheetwrite/pull/2087) [`2f70a5a`](https://github.com/chh-ay/sheetwrite/commit/2f70a5a8882f206cce3a31a0ac23e12d67799534) Thanks [@chh-ay](https://github.com/chh-ay)! - Find All's results run to the edges of the Find and Replace bar under a divider instead of sitting in a framed box of their own. A segmented control is as tall as the fields beside it, so the date picker's AM/PM matches its time fields. Notices put 8 px between their icon and message and keep their close button off the edge. Stacked notices are one card, their rows split by dividers, so the cells no longer show between them; on a grid narrower than 600 px they span its whole width, with the action under the message and 4 px between icon and message. On a phone, the status bar's progress is a thin bar along the top of the sheet tab row, so the tabs keep their whole width.

- [#2099](https://github.com/chh-ay/sheetwrite/pull/2099) [`66556fc`](https://github.com/chh-ay/sheetwrite/commit/66556fc2bf69a6720e3de08dfab763ea5d19df83) Thanks [@chh-ay](https://github.com/chh-ay)! - At a zoom other than 100%, scrolling no longer leaves text at the bottom or right edge of the grid, or just under the column headers, a shade off from what a full repaint draws. Cell borders now sit on whole screen pixels, so a border looks the same after a scroll as after a repaint.

- [#2065](https://github.com/chh-ay/sheetwrite/pull/2065) [`f92ea57`](https://github.com/chh-ay/sheetwrite/commit/f92ea573ab1ba5947ce3b503d04f34ae77a14d35) Thanks [@chh-ay](https://github.com/chh-ay)! - Menus, dialogs, panes and the ribbon space their parts on one 4-point scale: 4, 8, 12, 16, 24 and 32 px at the default unit. A control's side padding is 12 px, the space between an icon and its label 8 px, and a dialog's sides 24 px. The ribbon, the toolbar and the sheet tab bar take each space one step smaller (4, 4, 8, 12, 16, 24), and `--sheetwrite-unit` still scales every step together. A ribbon row's small buttons sit edge to edge, as in Excel. On a 320 px phone, a 12-hour time's fields in the date picker move under the Time label, and Format Cells' border buttons span the dialog, so neither runs past the screen's edge.
  
  CSS that reads the derived space tokens gets the new values:
  
  | Token | Before | Now |
  | --- | --- | --- |
  | `--sheetwrite-space-xs` | 4 px | 4 px |
  | `--sheetwrite-space-sm` | 6 px | 8 px |
  | `--sheetwrite-space-md` | 8 px | 12 px |
  | `--sheetwrite-space-lg` | 12 px | 16 px |
  | `--sheetwrite-space-xl` | 16 px | 24 px |
  | `--sheetwrite-space-2xl` | 20 px | 32 px |
  | `--sheetwrite-space-2xs` | 2 px | removed: use `--sheetwrite-space-xs` |
  | `--sheetwrite-space-3xl` | 24 px | removed: use `--sheetwrite-space-xl` |
  
  To keep a space you had, read the token that now holds its value: `-sm` for 8 px, `-md` for 12 px, `-lg` for 16 px, `-xl` for 24 px. Four role tokens read the same steps: `--sheetwrite-space-inside` (4 px), `--sheetwrite-space-related` (12 px), `--sheetwrite-space-inset` (16 px) and `--sheetwrite-space-group` (24 px).

- [`3ffd09f`](https://github.com/chh-ay/sheetwrite/commit/3ffd09f3efb7c1cb52a7e6d9a24443f5eb739870) Thanks [@BunHab](https://github.com/BunHab)! - The theme sets the fill handle's color on its own. `Theme.fillHandle`, or the `--sheetwrite-fill-handle` custom property, colors the handle at the selection's bottom-right corner. Without it the handle keeps the `selectionBorder` color, as before.

- [#2093](https://github.com/chh-ay/sheetwrite/pull/2093) [`6075549`](https://github.com/chh-ay/sheetwrite/commit/6075549f7c9d1215a7b0e09861fa32cb6fb4bde7) Thanks [@chh-ay](https://github.com/chh-ay)! - At a zoom other than 100%, scrolling sideways no longer leaves column edges, the row numbers' edge or underlines a shade off from what the grid draws when it repaints the whole sheet. At such a zoom, the column header's height and the row number column's width are now rounded to whole pixels.
- Updated dependencies: @sheetwrite/wasm@0.8.1

## 0.8.0

### Minor Changes

- [#1882](https://github.com/chh-ay/sheetwrite/pull/1882) [`428cb80`](https://github.com/chh-ay/sheetwrite/commit/428cb80fb65e6cd573238c6414f6a6360073e4ad) Thanks [@chh-ay](https://github.com/chh-ay)! - `@sheetwrite/core/adapter` exports the list of adapter events, `GRID_ADAPTER_EVENTS`, which maps each handler prop, such as `onGridChange`, to the event name the Vue adapter emits, such as `grid-change`. It also exports `forwardAdapterEvents`, which calls a host's current handlers when the grid fires their events, and `withoutAdapterEventHandlers`, which leaves the handler props out of the attributes put on the host. The React, Vue and Svelte adapters use them, so an event added to the grid reaches all three. Their props and events don't change.

- [#1912](https://github.com/chh-ay/sheetwrite/pull/1912) [`ae34461`](https://github.com/chh-ay/sheetwrite/commit/ae3446159ef81e5d09237c76c99ff1b2d77517bb) Thanks [@chh-ay](https://github.com/chh-ay)! - Host functions can be async, as Excel's custom functions can. A function that returns a promise shows `#BUSY!` until it settles, then its result, and the formulas that read it recalculate. Formulas that call it with the same arguments share one call and its result. With `cancelable: true` the function receives a call object first, whose `signal` aborts once no cell waits for the result: the cell was edited, cleared or recalculated with other arguments, or the grid was destroyed. A rejected promise shows `#VALUE!`. `whenFormulasCalculated(store)` from `@sheetwrite/core/functions` resolves once every call has settled. An XLSX export writes a `#BUSY!` formula without a saved result.
  
  A host function can return an error, such as `{ kind: "error", error: "#N/A" }`, which the formula shows; it showed `#VALUE!`.
  
  `getCellLoadState` reports a cell of a dense datasource sheet as `"unloaded"` while the grid shows it loading, as on a paged sheet; it reported `"loaded-empty"`.

- [#1533](https://github.com/chh-ay/sheetwrite/pull/1533) [`4709f55`](https://github.com/chh-ay/sheetwrite/commit/4709f559177b41165d246a7635e72edb90573c9a) Thanks [@chh-ay](https://github.com/chh-ay)! - Node and Bun load a bundled build of core: the `node` and `bun` export conditions of every entry point resolve to `dist/bundled/`, one build in which all entry points share each module. A fresh `import "@sheetwrite/core"` opens 35 files instead of 157, so it starts about 40% faster in Node and 20% faster in Bun. Bundlers keep the per-module files and drop what a page does not use, as before. The code stays readable: not minified, every name kept. Imports of internal files under `@sheetwrite/core/dist/` are not supported; use the entry points.

- [#1776](https://github.com/chh-ay/sheetwrite/pull/1776) [`7fb30d3`](https://github.com/chh-ay/sheetwrite/commit/7fb30d3d08f062ce3e375e81501d8dab753af014) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes get Excel's Format Axis › Labels › Label Position (`ChartAxis.labelPosition`: `low`, `high` or `none`; absent is Next to Axis). Low and High move an axis's labels to that end of the axis it crosses, so a bar or column chart with negative values can keep its category labels clear of the bars, and None hides the labels but keeps the axis line. XLSX reads and writes it as `c:tickLblPos`; before, a workbook that set Low, High or None drew its labels next to the axis.

- [#1792](https://github.com/chh-ay/sheetwrite/pull/1792) [`8e225eb`](https://github.com/chh-ay/sheetwrite/commit/8e225eb799a23c88eadf0c46ee122a2c3961192e) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's combo charts. In a column, line or area chart each series can take its own chart type (`ChartSeries.kind`: `column`, `line` or `area`, with its own `grouping`) and read a secondary value axis (`ChartSeries.secondaryAxis`). The series of one kind on one axis form one plot; plots draw areas behind columns behind lines, and the legend lists them in that order. The secondary vertical axis has its own scale and Format Axis options (`axes.y2`, `axes.y2Title`); deleting it puts its series on the primary axis, as in Excel, and `axes.x2` with `hidden: false` draws the secondary horizontal axis over the plot. Insert › Charts › Chart lists Excel's Insert › Combo Chart presets (Clustered Column - Line, Clustered Column - Line on Secondary Axis, Stacked Area - Clustered Column) and Custom Combination, each with its own icon; the chart panel sets each series's chart type and axis, and the Format pane formats the secondary axes. XLSX reads and writes them as Excel's plots on two pairs of axes, so an Excel combo chart imports and Excel opens Sheetwrite's combo charts as the same chart. `chartPlots`, `chartLegendOrder` and `isComboChart` are new in `@sheetwrite/core/codec`.

- [#1701](https://github.com/chh-ay/sheetwrite/pull/1701) [`2864bd3`](https://github.com/chh-ay/sheetwrite/commit/2864bd306cf8561549b501914aac13f8cf4e4713) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts take Excel's data table. Chart Elements › Data Table and Add Chart Element › Data Table (None, With Legend Keys, No Legend Keys) show the values in a table under the plot area of a column, bar, line or area chart, a column per category and a row per series, drawn as Excel draws it. Quick Layout 5 adds one with legend keys. The new `dataTable` field holds it, with its legend keys and its horizontal, vertical and outline borders, and XLSX writes and reads it as `c:dTable`.

- [#1547](https://github.com/chh-ay/sheetwrite/pull/1547) [`5121070`](https://github.com/chh-ay/sheetwrite/commit/51210706be93a88e57e1ccc6539d33dc40d90c4e) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts hold Excel's chart element formatting ([#1381](https://github.com/chh-ay/sheetwrite/issues/1381)). `ChartDefinition` gains `dataLabels` (Value, Category Name, Series Name, Percentage, Label Position and number format), `colors` (Chart Design › Change Colors: Colorful Palettes 2 to 4 and Monochromatic Palettes 1 to 13), `chartArea` and `plotArea` (Fill and Border), and `axes.x` and `axes.y` (Bounds Minimum and Maximum, Major unit, number format, and major and minor gridlines). Each `ChartSeries` gains `fill`, `line` (color, width in points and dash type), `marker` (Built-in type and size) and its own `dataLabels`. Colors are `#rrggbb` or a theme accent, `accent1` to `accent6`. Every field is optional, and an absent field keeps the automatic format, so existing documents draw as before.
  
  XLSX export writes them as DrawingML: `c:spPr`, `c:marker`, `c:dLbls`, axis `c:scaling`, `c:majorUnit`, `c:numFmt` and gridlines, and a Chart Colors part for the palette. The import reads them back, and keeps Excel's automatic colors automatic. The chart's style IDs round-trip as they are: `style`, the ID of its Office Chart Style part (Chart Design › Chart Styles), and `legacyStyle`, its `c:style`.
  
  An exported chart now has major gridlines on its value axis, as Sheetwrite draws it and as Excel's new charts do; before, Excel opened it without gridlines.

- [#1556](https://github.com/chh-ay/sheetwrite/pull/1556) [`fb94e24`](https://github.com/chh-ay/sheetwrite/commit/fb94e2499298e6ac253f6c4539d60251e24a3c1b) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts can be formatted by hand in the grid, as in Excel ([#1381](https://github.com/chh-ay/sheetwrite/issues/1381)). A selected chart shows the **Chart Elements** button (+), with check boxes for Axis Titles, Chart Title, Data Labels, Gridlines and Legend. The contextual **Chart Design** tab shows while a chart is selected, with **Add Chart Element**, **Quick Layout** (Layout 1 to 11), **Change Colors** and **Chart Styles**. **Format Chart Area…** on the chart's menu, and **More Options…**, open the **Format** pane, whose Element list picks the chart area, the plot area, an axis, the data labels or a series and shows its Fill, Border or Line, Marker, Axis Options, Label Options and Number sections. Each change is one undo step. `grid.getSelectedChart()` returns the selected chart. The pane and the flyout load with the side panels, on first use.

- [#1813](https://github.com/chh-ay/sheetwrite/pull/1813) [`55ed695`](https://github.com/chh-ay/sheetwrite/commit/55ed69516a1f3c23eb34b0ecef2ae6a3ca9ef2d3) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's radar charts. `ChartKind` gains `radar`: a spoke per category from the top, clockwise, a polygon gridline at each value tick, the value labels up the first spoke and each series as a closed line, as Excel draws Radar. A series with a marker draws it, as Radar with Markers does, and `ChartDefinition.radarFilled` fills each series instead, as Filled Radar does. The value axis ends at the first tick past the data, Categories in reverse order run anticlockwise, and a deleted axis keeps the web. Insert › Charts › Chart lists Radar, Radar with Markers and Filled Radar, each with its own icon, and puts a new radar's legend at the top; Chart Elements and the Format pane leave out the axis titles, data table and smoothed line a radar does not have. XLSX reads and writes `c:radarChart` with `c:radarStyle`; Excel opens the files without a repair and draws them as Sheetwrite does.

- [#1765](https://github.com/chh-ay/sheetwrite/pull/1765) [`43adc47`](https://github.com/chh-ay/sheetwrite/commit/43adc47fc47dbfd1e913459c32d576c22de7d605) Thanks [@chh-ay](https://github.com/chh-ay)! - Column, bar, line and area charts get Excel's Stacked and 100% Stacked types (`ChartDefinition.grouping`: `stacked` or `percentStacked`). Each series stacks on the ones before it: bars stack positive and negative values apart, lines and areas keep a running total, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Stacked bars overlap fully at Excel's 150% gap width, their data labels sit in the middle of each bar, an area's labels sit in the middle of its band, and a stacked column, line or area chart's legend at the side lists the last series first, as Excel does. Insert › Charts › Chart and the chart panel's types list the eight new types, each with its own icon. XLSX reads and writes them as `c:grouping`, with Excel's gap width and overlap.
  
  Automatic value axes step as Excel's do: by 1, 2 or 5 times a power of ten (never 2.5), in at most 12 steps, with ticks at least 44 px apart across a bar chart's or a scatter chart's horizontal axis. A 100% stacked bar chart at Insert › Chart's size now steps by 20%, and a bar chart with a side legend by 2, as in Excel.

- [#1592](https://github.com/chh-ay/sheetwrite/pull/1592) [`228f86f`](https://github.com/chh-ay/sheetwrite/commit/228f86f6312df0d065f6473f62a3e0486e4e12b0) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart commands come with the charts add-on: Insert › Chart, PivotChart, the Chart Design tab, the chart panel, and a chart's Edit chart, Format Chart Area… and Chart Elements show only once `chartsAddon()` from `@sheetwrite/charts` is installed. Without it, charts in a document are still kept, saved, synchronized and exported, show as frames with their titles, and can be deleted. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1822](https://github.com/chh-ay/sheetwrite/pull/1822) [`88f8391`](https://github.com/chh-ay/sheetwrite/commit/88f83916400ec7e32640d54bdde165a1b5d81024) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook's data model may hold stored tables: read-only tables whose rows only Excel's data model has, such as a Power Query query loaded only to the Data Model. `DataModel.storedTables` lists them (`StoredTable`: name, row count, columns and their types); measures, calculated columns, relationships, hierarchies, date tables and model pivots name one by its ID as they name a workbook table. A store reads their rows from the workbook's kept data model part each time it loads the workbook, through the XLSX add-on's new `modelStore` part (`XlsxModelStoreReader`), and `store.getStoredTableStatus(id)` says whether they are loading, ready, or unavailable and why. Until Sheetwrite writes stored tables back, an XLSX export after a change to such a model still asks before it drops Excel's model.

- [#1828](https://github.com/chh-ay/sheetwrite/pull/1828) [`c5d66ff`](https://github.com/chh-ay/sheetwrite/commit/c5d66ff81f5b219b5fac48526ec9142f12475d05) Thanks [@chh-ay](https://github.com/chh-ay)! - The data model's panels list stored tables, the read-only tables only Excel's data model holds. The Data Model panel shows each one after the worksheet tables, marked Read-only, with its row count and, until its rows have loaded, why they are not there yet. The Relationships, Measures, Calculated Columns and Hierarchies pickers name it with the same mark and row count, and PivotTable Fields shows a stored base or related table's row above its fields. Data Model, Relationships and Measures appear for a workbook whose only model table is a stored table, and Insert › PivotTable's "Use this workbook's Data Model" can base a pivot on one. Mark as Date Table accepts a stored table's column only when Excel's model types it as dates, and a relationship's keys on a stored table are checked once its rows have loaded.

- [#1587](https://github.com/chh-ay/sheetwrite/pull/1587) [`3fbf024`](https://github.com/chh-ay/sheetwrite/commit/3fbf0248f3651bd22b00088010a06523b15197a3) Thanks [@chh-ay](https://github.com/chh-ay)! - Dashboards are an add-on: `dashboardsAddon()` from the new `@sheetwrite/core/dashboards` entry point, installed with `initSheetwrite({ addons: [dashboardsAddon()] })`, shows dashboard sheets and adds Insert › Dashboard (New Dashboard and KPI Card) to the ribbon and toolbar. Without it, dashboard sheets are still kept by snapshots, undo, sync, XLSX and `grid.actions.newDashboard()`, but show no items, and a page that shows no dashboards no longer carries the dashboard view's loader. The ribbon, the toolbar and the KeyTips now read one command registry, into which an add-on places its own groups, and the cell context menu, the ribbon's menus and the toolbar take each built-in command's label, glyph and handler from one table.
  
  Migration: in an app that shows dashboards, `import { dashboardsAddon } from "@sheetwrite/core/dashboards"` and add `dashboardsAddon()` to `initSheetwrite({ addons })`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1911](https://github.com/chh-ay/sheetwrite/pull/1911) [`776e954`](https://github.com/chh-ay/sheetwrite/commit/776e954bea2f7f6611ddb106f5468a45f2d2fc9f) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell formatted as a date, a date and time or a time gets a picker under its editor. It opens on F2, a double-click or a tap. Typing in a cell keeps it closed until Alt+Down, and typed entry works as before. Alt+Down moves into the calendar: the arrow keys move a day or a week, Page Up and Page Down a month (with Shift, a year), Home and End go to the week's ends, Enter commits and Escape cancels. A format with a time adds hour, minute and, when the format shows them, second fields, plus AM/PM for a 12-hour format. The picker writes the text Excel's formula bar shows, so the entry passes the same checks as typed text. It reads Excel's 1900 date serials, the fictional 29 February 1900 included. Month and weekday names and the first day of the week follow the column's `numberLocale`. On a touch screen the days are 44 px targets and the keyboard stays down until Type. Where the grid is too small for the popover, the picker opens as a bottom sheet across the screen. The new `datePicker` grid option, which the React, Vue and Svelte grids also take, turns the picker off (`false`) or replaces it with a `CellEditor`.
  
  The cell editor grows over the cells beside it while its text is wider than its cell, as Excel's does: to the left for right-aligned text and both ways for centred text, up to the grid's edge. Text in a cell at the right edge of a phone's screen shows whole.

- [#1763](https://github.com/chh-ay/sheetwrite/pull/1763) [`73ff2b4`](https://github.com/chh-ay/sheetwrite/commit/73ff2b436977eb9facb73572b138eef8e4e00419) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: calculated columns, as Power Pivot's. A calculated column adds a DAX formula column to a model table, computed per row; measures read it and model pivots group by it. The store's `getCalculatedColumns`, `setCalculatedColumn` and `removeCalculatedColumn` and the Calculated Columns panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them. The field list no longer squeezes a pivot's own fields to nothing when related tables or measures fill its pane, and on a phone the first Field List press opens it. XLSX export writes them into Excel's data model with their values, Excel calculates the same values, and import reads them back from Excel's files.

- [#1755](https://github.com/chh-ay/sheetwrite/pull/1755) [`8bca268`](https://github.com/chh-ay/sheetwrite/commit/8bca26839151c22748e5e42995d09f003d141b63) Thanks [@chh-ay](https://github.com/chh-ay)! - Tables can be marked as date tables, as with Excel's Mark as Date Table: in the data model panel, pick a table's date column, or call `store.setDateTable({ table, column })` and `store.removeDateTable(table)`. A filter on a date table's date column, such as the dates `TOTALYTD` computes, replaces every other filter on that table, so a month on the rows no longer cuts a year to date down to that month. As in Excel, a table related to the facts by a column of dates acts as a date table without a mark, and a table related by another key, such as a whole-number `DateKey`, acts as one only when marked. The mark is undoable, synced and kept in version history. XLSX export writes it into Excel's data model, where Excel opens the table marked, and import reads Excel's marks.

- [#1775](https://github.com/chh-ay/sheetwrite/pull/1775) [`e5f7d53`](https://github.com/chh-ay/sheetwrite/commit/e5f7d53c669227b8d7cf599b056b6558069020b9) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: hierarchies, as Power Pivot's. A hierarchy orders some columns of a model table into levels, such as Year, Quarter and Month. The store's `getHierarchies`, `setHierarchy` and `removeHierarchy` and the Hierarchies panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them: ticking one puts its levels on Rows. XLSX export writes them into Excel's data model with their members, Excel's PivotTable Fields lists and drills them, and import reads them back from Excel's files.
  
  The Measures, Calculated Columns and Hierarchies panels list their entries as the Name Manager lists names: selecting a row edits it, and its Remove icon deletes it. A hierarchy's levels move with Move Up and Move Down icons, new glyphs on the icon sheet. A list row without a second line now centres its name on its buttons, and a row without a leading icon starts its text at the row's padding.

- [#1714](https://github.com/chh-ay/sheetwrite/pull/1714) [`31522c1`](https://github.com/chh-ay/sheetwrite/commit/31522c155f12cfee0b7babe8da0f2e93f5fb189f) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures of the data model are DAX, the formula language of Excel's Power Pivot, so a measure from Excel works in Sheetwrite and its formula text is what Excel's data model holds. A measure can use `VAR`/`RETURN`, `'Table Name'[Column]`, the iterators `SUMX`, `AVERAGEX`, `MINX`, `MAXX` and `COUNTX`, `FILTER`, `ALL` and `ALLEXCEPT` over tables, `VALUES`, `DISTINCT`, `DISTINCTCOUNT`, `COUNTROWS`, `RELATED`, `DIVIDE` and `IN`, and `CALCULATE` with any filter on one column or a table expression, with DAX's row context and context transition. Values follow DAX, so an aggregate of no rows is BLANK and `BLANK()+1` is 1. Every function's results were checked against Excel's own data model.
  
  Measures written in 0.7's cell formula subset are DAX already and keep working. Array arithmetic over columns is not DAX: write `=SUMPRODUCT(T[a],T[b])` as `=SUMX(T, T[a]*T[b])`. `getMeasureStatus` reports `syntax` for a formula that is not DAX or calls a function DAX does not have, and renaming a table, column or measure rewrites DAX references. The engine exports `checkDaxSyntax` and `renameDaxReference`.

- [#1749](https://github.com/chh-ay/sheetwrite/pull/1749) [`a0d83c1`](https://github.com/chh-ay/sheetwrite/commit/a0d83c11118e5aa0785e2e9bc6650a7363f4d712) Thanks [@chh-ay](https://github.com/chh-ay)! - Relationships of the data model can be inactive, as in Excel: `active: false` on a relationship, or the Active box in the Relationships panel. Two tables may then relate through several key pairs, with one active path between them. A measure turns an inactive relationship on with `USERELATIONSHIP` as a `CALCULATE` filter argument, so `=CALCULATE(SUM(Orders[Qty]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))` is the quantity shipped on each day. Pivots group only through active relationships, and the values were checked against Excel's own data model.
  
  XLSX export writes an inactive relationship into Excel's data model as Excel does, so Excel lists it as inactive and computes `USERELATIONSHIP` measures with the same values, and import reads the inactive relationships of an Excel data model.

- [#1524](https://github.com/chh-ay/sheetwrite/pull/1524) [`91eed47`](https://github.com/chh-ay/sheetwrite/commit/91eed47755a5ba1cef6778a5ff9f2834f59c6af5) Thanks [@chh-ay](https://github.com/chh-ay)! - Every function, LAMBDA, GROUPBY and PIVOTBY, pivot table and data model computes with `@sheetwrite/wasm`, and `@sheetwrite/formulas` is no longer published. The engine downloads a primary module about the size of the 0.7 default engine, and loads 15 engine families on demand: `stats`, `finance`, `engineering`, `math`, `array`, `lambda`, `text`, `dates`, `database`, `pivot`, `dax`, `forecast`, `xlsx`, `memory` and `functions`. A formula that calls a function of a family that has not loaded shows `#GETTING_DATA`, and recalculates when the family arrives. Node loads every family with the engine. `initSheetwrite({ engine: { preload } })` loads families up front (`"all"` or a list), `loadEngineFamilies(names)` loads them later, and an add-on lists the families it needs in `engineFamilies`. Core exports the `EngineFamily` and `EngineOptions` types; `@sheetwrite/wasm` exports `FAMILY_NAMES`, `FAMILY_BITS`, `families` and `EngineFamily`, and ships each family as `pkg/families/<name>.wasm`, which bundlers copy through `new URL(..., import.meta.url)`.
  
  Migration: remove `@sheetwrite/formulas` from your dependencies and `engine: formulas` from `initSheetwrite()`; the `SheetwriteEngine` type is removed. To keep every function resident from the start, as the full engine was, call `initSheetwrite({ engine: { preload: "all" } })`. `grid.getRuntimeResourceSnapshot()` and `SheetwriteStore#getRuntimeResourceSnapshot()` now return a promise; await them. Pivot tables no longer show saved values without computing them: they compute once the `pivot` family loads. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1853](https://github.com/chh-ay/sheetwrite/pull/1853) [`deaf78b`](https://github.com/chh-ay/sheetwrite/commit/deaf78b3d02df62295e422afcb75215106ae6161) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** the engine can start from the whole set of compiled modules, and its WASM files have stable subpaths. `initSheetwrite({ source })` and the adapters' `wasmSource` take `EngineModules`, `{ engine, families }`, with a `WebAssembly.Module` for the primary and every family. With it, the engine reads and fetches no `.wasm` file. This lets it run on Cloudflare Workers, where WebAssembly cannot be compiled from bytes and a family loaded from its URL failed with `Fetch API cannot load`, and one compiled set can serve every worker. `@sheetwrite/wasm/modules` exports one as `engineModules`: Node and Deno compile it with `import source`, Workers through wrangler's `.wasm` module imports, and Bun, which cannot parse `import source` yet, by compiling the same files. It also exports `historyModule` for the version history's `kernel` option.
  
  ```ts
  import { initSheetwrite } from "@sheetwrite/core";
  import { engineModules } from "@sheetwrite/wasm/modules";
  
  await initSheetwrite({ source: engineModules });
  ```
  
  A compiled engine that lacks a family, or holds something other than a `WebAssembly.Module`, makes `initSheetwrite()` reject with `initialization-failed`, naming each family at fault. In Node, the start takes as long as before.
  
  Migration: `@sheetwrite/wasm/wasm` is now `@sheetwrite/wasm/engine.wasm`, and `@sheetwrite/wasm/history/wasm` is `@sheetwrite/wasm/history.wasm`; each family is at `@sheetwrite/wasm/families/<family>.wasm`. `source` and `wasmSource` no longer take a compiled `WebAssembly.Module` alone, which held only the primary while the families were still fetched and compiled from bytes: pass `{ engine, families }` or `engineModules` instead. A URL, `Request`, string or bytes of the primary works as before. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1687](https://github.com/chh-ay/sheetwrite/pull/1687) [`5b452fb`](https://github.com/chh-ay/sheetwrite/commit/5b452fbe082b325bfb3a4a24b016a01e13fc103b) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine refuses the formulas Excel refuses at entry, as typed entry already did: a call of a built-in function with too few or too many arguments, an incomplete pair (`=COUNTIFS(A1:A9)`), or a value where a reference must be (`=COUNTIF(1,1)`, `=ROW({1})`). Such a formula behaves as one that does not parse: an API call or snapshot keeps it and its cell shows `#VALUE!`. XLSX import drops it and keeps the cell's saved value, and XLSX export writes the cell's value instead, each with the new `formula-loss` warning, as Excel removes such a formula from a workbook it opens. The rules come from the formula contract inventory, read by the engine's build and by formula help; `FormulaArgumentMetadata` gains `paired` and `refusesValues`. The inventory now matches Excel 16.0's entry rules for `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `TEXTSPLIT`, `PROB`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `SORTBY`, `AGGREGATE` and `COUNTBLANK`.

- [#1572](https://github.com/chh-ay/sheetwrite/pull/1572) [`e80c7d7`](https://github.com/chh-ay/sheetwrite/commit/e80c7d7d5cb495dd973745f12b9cab7c93fabe06) Thanks [@chh-ay](https://github.com/chh-ay)! - Errors that Sheetwrite writes now carry a stable `messageId`, such as `"addon-listed-twice"`, that names the exact failure; `SheetwriteError.toJSON()` includes it. The new errors reference in the docs lists every id with its English text. `code` and the English `message` are unchanged.

- [#1848](https://github.com/chh-ay/sheetwrite/pull/1848) [`73c98f5`](https://github.com/chh-ay/sheetwrite/commit/73c98f55e794321432b21579d17ee6c931975cfa) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid in a shadow root takes its styles from one import: `import sheet from "@sheetwrite/core/styles.css" with { type: "css" }` gives a `CSSStyleSheet`, and `shadowRoot.adoptedStyleSheets = [sheet]` styles the grid and the menus, lists and dialogs it opens in that root. The icon sheet still loads from `styles/icons.svg`. Before, a shadow root could not use the stylesheet: `styles.css` was a list of `@import`s, and a module or constructed stylesheet drops `@import` rules.
  
  `@sheetwrite/core/styles.css` now resolves to `dist/styles.css`, which the core build writes with every part inlined, in the same order. `import "@sheetwrite/core/styles.css"` loads the same rules as before, and a `<link>` to the URL it resolves to loads them in one request instead of twelve. The package-root `styles.css`, which a page may link by its file path, is still the list of parts, and the parts under `@sheetwrite/core/styles/` are unchanged. TypeScript needs an ambient declaration for CSS module scripts, which Sheetwrite does not ship; see [Shadow DOM](https://www.sheetwrite.dev/docs/features/formatting/styles/#shadow-dom).

- [#1936](https://github.com/chh-ay/sheetwrite/pull/1936) [`947bdf7`](https://github.com/chh-ay/sheetwrite/commit/947bdf720bbb131da98d7cfd543680c2dd83b262) Thanks [@chh-ay](https://github.com/chh-ay)! - Freeze panes by dragging, as in Google Sheets: a grip on the row header marks where the frozen rows end and one on the column header where the frozen columns end, at the headers' edges while nothing is frozen. A drag shows a dashed line where the freeze lands and a tip on the headers, clear of the cells, that says what it freezes; Escape cancels it. The last frozen row or column still resizes from its own side of the line, with a mouse or a finger. Each grip is a separator the keyboard and screen readers reach: the arrow keys freeze one row or column more or less, Home unfreezes and End freezes as many as fit. On a touch screen a grip's target is 44 px. The grips hide over a split, on a dashboard and in a read-only grid.

- [#1688](https://github.com/chh-ay/sheetwrite/pull/1688) [`b1d894f`](https://github.com/chh-ay/sheetwrite/commit/b1d894f6718c9b7660edc7c4d9931fd2d784dc29) Thanks [@chh-ay](https://github.com/chh-ay)! - **Visible change: a loading value is now `#GETTING_DATA`, Excel's name for it, in place of `#LOADING!`.** A formula whose engine family or datasource cells have not loaded yet has the value `#GETTING_DATA`: `getCell` returns it, `ERROR.TYPE` gives 8 for it, and the grid still paints the loading bar where its text would be. Code that compared a value with `"#LOADING!"` compares it with `"#GETTING_DATA"` now.
  
  Typing `#SPILL!`, `#CALC!` or `#GETTING_DATA` into a cell, in any letter case, stores that error value, as Excel does: `ERROR.TYPE` gives 9, 14 and 8, and `CellErrorCode` names all three. A typed `#GETTING_DATA` shows its text, not the loading bar, and a screen reader reads it as written. A formula may contain `#GETTING_DATA`, while Excel refuses `=#SPILL!` and `=#CALC!` when they are entered, and so does the grid.
  
  An error value too wide for its cell shows a run of `#`, as a number does and as Excel shows `#########` for `#GETTING_DATA` at the default column width. An error value no longer spills over empty cells beside it.

- [#1941](https://github.com/chh-ay/sheetwrite/pull/1941) [`c74e817`](https://github.com/chh-ay/sheetwrite/commit/c74e817f60a95fa0bcc5787956cae751e8a6ff77) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.notify({ message, kind, action, duration })` shows a notice over the grid's cells: info, success, warning or error, with an optional button such as Undo. Notices never take the focus, stay clear of the active cell, clear themselves after their duration (which stops while the pointer is over them or the focus is in them), stack up to three, and are read once by screen readers, a warning or an error at once. In the spreadsheet shell, F6 reaches them and Escape dismisses one.
  
  `grid.progress({ message, value, count, cancel })` shows long work after a short delay, in the shell's status bar as Excel shows Calculating, and returns `update()` and `done(outcome?)`. Screen readers hear it once when it shows and once when it ends. The grid option `progress: "statusBar" | "prominent"` chooses where it shows.
  
  The grid's own messages are notices: a refused paste, cells a validation rule refused, rows a filter hid during a cut or paste, a failed command, and a failed export, which now offers Try again. XLSX import and export and Refresh All show their progress, and so do async custom functions: `Waiting on 3 results`, with Cancel aborting the calls.

- [#1930](https://github.com/chh-ay/sheetwrite/pull/1930) [`27499c0`](https://github.com/chh-ay/sheetwrite/commit/27499c03b29fc588a48e6499a278d18a9e8aebf8) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.getViewState()` returns what a person sees of the workbook as plain JSON: the active sheet, and each sheet's selection, scroll and zoom. `grid.restoreViewState(state)` gives it back after a reload. A sheet you switch away from and back to now keeps its selection on the same cells and its scroll on the same top-left cell, even when rows were hidden, sorted or filtered or the zoom changed in between.
  
  `grid.getScrollPosition()` and `grid.setScrollPosition(position)` read and set the active sheet's scroll as the top-left cell of its scrolling pane, as Excel saves `topLeftCell`, plus how far into that cell at 100 % zoom, so it holds at any zoom and in a right-to-left sheet. Rows are sheet rows, so a sort or filter applied since leaves the selection on the same cells, and a row hidden since scrolls to the top of the next row that shows. Rows clamp to the sheet's last row, columns to the grid's last column, and zoom to 0.1–4. Sheets the workbook lacks or hides are skipped. A value that is not a view state applies none of it and throws a `SheetwriteError` naming the first field that is wrong.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history checks archived commits by the same ID rule as new ones: a mutation, author or restored version ID of at most 256 UTF-8 bytes. An archive written before 0.7.0 that holds a longer ID, such as 129 "é", now fails to replay with an `integrity` `HistoryError`. Document IDs keep their bound of 256 UTF-16 code units.

- [#1904](https://github.com/chh-ay/sheetwrite/pull/1904) [`0752cf9`](https://github.com/chh-ay/sheetwrite/commit/0752cf98ceb6bf3cbd7e629a490d7975beaefb48) Thanks [@chh-ay](https://github.com/chh-ay)! - Plain `http://` links are kept, as Excel keeps them. `isSafeExternalHyperlink` admits an absolute `http:` URL under the rules of `https:`: a host, no user name or password, no control characters, at most 2,048 characters. XLSX import keeps an Excel file's `http://` links instead of dropping them with a `hyperlink` warning, and export writes them back. `setHyperlink`, synced operations, pasted links and the ribbon's **Link** form accept them, and following one opens it in a new tab with `noopener,noreferrer`, as an `https:` link does. Every other scheme, such as `javascript:`, `vbscript:`, `data:` and `file:`, is still refused.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - `IndexedDbPendingCommitStorage` no longer migrates pending commits stored by 0.1.0. A database still in the 0.1.0 layout opens with an empty queue; its old records are dropped rather than replayed. Commits stored by any later version load as before. Nothing to change in your code.

- [#1797](https://github.com/chh-ay/sheetwrite/pull/1797) [`0ab295c`](https://github.com/chh-ay/sheetwrite/commit/0ab295c405b5926bbcbdaa0209d23e80df5b294b) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel workbook whose data model has a table that Power Query loads is saved with its model intact. A table loaded to a worksheet table and to the Data Model reads as that worksheet table, with its measures and relationships. A table loaded only into the Data Model ("Only Create Connection" and "Add to Data Model") keeps its data, measures, relationships and PivotTables in Excel's model, which a save writes back unchanged while the data model, the saved queries and the sheets of the model's tables are as opened. After a change there, the save writes Sheetwrite's model and reports each table only Excel's model held with the new warning code `model-loss`, whose `lost` field says what is lost. `grid.confirmXlsxExport(warnings)` asks the user before such a file is written, as Excel's compatibility checker does.

- [#1901](https://github.com/chh-ay/sheetwrite/pull/1901) [`59c31ae`](https://github.com/chh-ay/sheetwrite/commit/59c31ae27abbca04e5a7346ecf57b1491444005b) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** following a link now does what Excel does. Ctrl+click (Cmd+click on macOS), a tap on a link on touch, the cell menu's **Open Hyperlink** and `grid.activateHyperlink()` open an `https:` or `mailto:` link in a new tab with `noopener,noreferrer`, and go to a link into the workbook, selecting its cells. The new default `hyperlinkActivation` is `"open"`; `"event-only"`, `"internal-navigation"` and `"disabled"` stay. `hyperlink-activate` still fires first, with the target validated again, and its new `preventDefault()` keeps the grid from following the link. On macOS, Ctrl+click no longer follows a link, because it opens the cell menu.
  
  Migration: a host that opened links from its `hyperlink-activate` listener calls `event.preventDefault()` there, or sets `hyperlinkActivation: "event-only"` to keep the 0.7 behavior. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Documents and `setNamedRange` operations accept only names Excel accepts. The names Sheetwrite 0.7 also kept, such as `R`, `RC`, `R1C1` or a name past 255 characters, now fail validation with `invalid-value` at `namedRanges[i].name`. Rename such a name before loading the document, for example `R` to `R_`.

- [#1850](https://github.com/chh-ay/sheetwrite/pull/1850) [`86961be`](https://github.com/chh-ay/sheetwrite/commit/86961be50df4f8cfc1c97348c9a26aea78285adf) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** Sheetwrite now states the oldest browsers and Node it runs on, and needs Chrome 140, Edge 140, Firefox 133, Safari 18.2 (on macOS and iOS) or Node 25, or later versions. Node 24 is no longer supported. On an older runtime `initSheetwrite()` rejects with a `SheetwriteError` whose `code` is the new `"unsupported-runtime"`, and whose message names these versions.
  
  These are the first versions with the `Uint8Array` base64 and hex methods, which now write, read and check all base64 and hex text. Workbooks that keep large parts of their source file, such as pictures or an Excel data model, open and save several times faster: with an 8 MB picture, opening takes about a sixth of the time and saving about a third. Committing a sort of a million rows is about 30 ms faster.
  
  Migration: move servers and scripts that load `@sheetwrite/*` packages to Node 26, the long-term support release. A host that still serves older browsers can catch `"unsupported-runtime"` and show its own message, or stay on 0.7. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/) and [Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers).

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

- [#1924](https://github.com/chh-ay/sheetwrite/pull/1924) [`1fad39d`](https://github.com/chh-ay/sheetwrite/commit/1fad39de54796b1f9f084bd68ae6bf2a6bd26e44) Thanks [@chh-ay](https://github.com/chh-ay)! - Pictures come in as in Excel: Insert › Illustrations › Pictures (KeyTip P, `grid.actions.insertPictures()`) picks image files from the device, an image on the clipboard pastes as a picture at the active cell, and image files dropped on the cells land where they drop. With a picture selected, Copy and Cut write its image as PNG, and a paste in the same grid places it again with its alt text, mode and size. A file or clipboard image that is not a PNG, JPEG, GIF, WebP, BMP or SVG within the size limits is refused with a message.

- [#1928](https://github.com/chh-ay/sheetwrite/pull/1928) [`1564ffc`](https://github.com/chh-ay/sheetwrite/commit/1564ffcc71dbd82a22c407bd5bb3756a03adcaba) Thanks [@chh-ay](https://github.com/chh-ay)! - A picture has Excel's context menu: Cut, Copy, Paste, Bring to Front, Send to Back, Edit Alt Text… and Delete Picture. Edit Alt Text… opens the Alt Text dialog, where the description screen readers read is written, or the picture is marked as decorative. Hosts run the same with `grid.arrangePicture(id, "front" | "back")` and `grid.editPictureAltText(id?)`.

- [#1916](https://github.com/chh-ay/sheetwrite/pull/1916) [`9d8720c`](https://github.com/chh-ay/sheetwrite/commit/9d8720c3d96095c5fec064a55339e7fd03506698) Thanks [@chh-ay](https://github.com/chh-ay)! - Pictures float over a worksheet, as Excel's Insert › Pictures places them.
  
  `grid.insertPicture(source, { at, altText, name })` takes a PNG, JPEG, GIF, WebP, BMP or SVG image as a `Blob`, `ArrayBuffer` or `Uint8Array`:
  
  - **Checks.** The image is at most 5 MB and 16,384 pixels on a side. Its format is read from its own bytes, never from a file name or MIME type, and it is decoded off the main thread before it is accepted. A bitmap is stored as PNG. Anything else rejects with a `SheetwriteError` whose code is `invalid-picture`.
  - **Placement.** The picture lands at the active cell at the image's own size, scaled down to fit the visible cells. It moves with its cell but keeps its size, Excel's default for a picture.
  
  The document holds each image once, in `Workbook.media`, and each picture in `Sheet.pictures`. A picture's anchor is one of Excel's three modes:
  
  - `twoCell`: move and size with cells;
  - `oneCell`: move but don't size;
  - `absolute`: don't move or size.
  
  Row and column inserts, deletes and moves follow the picture's mode. Undo puts back the exact corners a deletion collapsed.
  
  The new `addMedia`, `setPicture` and `removePicture` operations carry pictures through undo, sync, persistence and version history. Snapshots validate every image against its bytes.
  
  A selected picture moves by drag or arrow keys and resizes from its handles. A corner handle keeps its proportions, as Lock aspect ratio does. Delete removes it.
  
  Screen readers name a picture by its alt text. `getPictures`, `setPicture`, `removePicture`, `selectPicture`, `getSelectedPicture` and the `picture-select` event complete the API.
  
  On a touch screen, the resize handles of pictures, charts and slicers take a 44 px hit area around their small squares.

- [#1931](https://github.com/chh-ay/sheetwrite/pull/1931) [`b49bf0e`](https://github.com/chh-ay/sheetwrite/commit/b49bf0e93db4220d607a7d6e1ca7576c634f98f2) Thanks [@chh-ay](https://github.com/chh-ay)! - Pictures open from and save to XLSX as Excel's own pictures. Import reads each picture with its placement (Move and size with cells, Move but don't size with cells, or Don't move or size with cells), name, alt text, decorative mark and locked aspect ratio, and checks every image part as untrusted: its format and size come from its own header, and anything other than a PNG, JPEG, GIF or SVG within the picture limits stays a kept part. A linked, cropped, turned or grouped picture stays a kept part too. Export writes each image once under `xl/media`; an SVG goes with the PNG rendition Excel shows, and a WebP, which Excel cannot draw, as that PNG alone. An inserted SVG or WebP now keeps its PNG rendition in `WorkbookMedia.fallback`.

- [#1518](https://github.com/chh-ay/sheetwrite/pull/1518) [`6f4918c`](https://github.com/chh-ay/sheetwrite/commit/6f4918c2ec185a6016cc35ad020ac28f9100bbb9) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Excel's PivotTable Analyze and Design tabs, which show while the active cell is in a pivot. Analyze has PivotTable Name and Options, Field Settings, Refresh and Refresh All, Change Data Source, Clear All and Clear Filters, Select (Labels and Values, Values, Labels, Entire PivotTable), Move PivotTable, PivotChart, Recommended PivotTables and Field List. Design has Subtotals, Grand Totals, Report Layout (compact and tabular form), the PivotTable Style Options and the PivotTable Styles gallery. Add Excel's Value Field Settings (Custom Name, which refuses a source field's name as Excel does, Summarize Values By and Number Format through Format Cells), PivotTable Options, Change PivotTable Data Source, Move PivotTable and Recommended PivotTables (also on Insert › Tables). Data › Refresh All also refreshes pivots. New `PivotDefinition` options `autofitColumns` (Excel's "Autofit column widths on update", on by default) and `preserveFormatting` ("Preserve cell formatting on update"), kept in XLSX as `useAutoFormatting` and `preserveFormatting`. The Recommended PivotTables preview is styled by the new stylesheet part `styles/pivot-dialogs.css`.

- [#1462](https://github.com/chh-ay/sheetwrite/pull/1462) [`3d3ee23`](https://github.com/chh-ay/sheetwrite/commit/3d3ee2354baeb16bebdb2252e020e4d911f4f5cb) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivots draw in Excel's default PivotTable style, PivotStyleLight16, so a pivot stands out from plain cells: a light Accent 1 header row with a line under it, bold subtotal rows, a bold Grand Total row with the header fill and a line over it, a bold Grand Total column, and compact row labels indented one level per row field. The colours are tinted toward the grid's background, so they read in light and dark themes, and they draw under the cells' own formats. A dashboard's pivot view draws the same style. The new `PivotDefinition.style` (`PivotStyle`) holds the style name and Excel's PivotTable Style Options: `rowHeaders`, `columnHeaders`, `bandedRows` and `bandedColumns`. XLSX import keeps a pivot's `pivotTableStyleInfo` name and options, and export writes them. The new `CellStyle.indent` is Excel's Format Cells indent level (0 to 250); the grid paints it and XLSX keeps it as `<alignment indent>`.

- [#1484](https://github.com/chh-ay/sheetwrite/pull/1484) [`897815a`](https://github.com/chh-ay/sheetwrite/commit/897815a0a47fdfd2c466b5307a395e694bf23413) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables gain Excel's Show Values As, grouping, calculated fields and sort by value, computed by the engine's `pivot` family. A value field's `showValuesAs` shows its cells as % of Grand Total, % of Column Total, % of Row Total, % Of, % of Parent Row, Column or Total, Difference From, % Difference From, Running Total In, % Running Total In, Rank Smallest to Largest or Largest to Smallest, or Index, with Excel's base field and base item (including (previous) and (next)); shares show as `0.00%` unless the field has its own number format. A definition's `groups` add grouped fields (`PIVOT_GROUP_FIELD_BASE + g`): dates by years, quarters, months, days, runs of days, hours, minutes or seconds with Excel's items (`2024`, `Qtr1`, `Jan`, `1-Jan`, `<1/1/2024`), number ranges (`0-9`, `10-19`), and Group Selection's named groups. `calculatedFields` add formulas over other fields' sums, such as `=(Revenue - Cost) / Revenue`, which value fields name by `PIVOT_CALCULATED_FIELD_BASE + c`; totals evaluate the formula on their own sums, as in Excel. A sort's `byValue` orders a field's items by a value field in the Grand Total or a chosen column. `getPivotFields` reports each number field's `automaticDateGroups`, the parts Excel's automatic date grouping adds when a date field goes to Rows or Columns.

- [#1559](https://github.com/chh-ay/sheetwrite/pull/1559) [`e323540`](https://github.com/chh-ay/sheetwrite/commit/e32354043c8865ec29848dd05c675d50a9148a8b) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivots expand and collapse their items as Excel's do: the +/- buttons before an outer item's label, a double-click on the label, and Expand/Collapse in the PivotTable menu (Expand, Collapse, Expand Entire Field, Collapse Entire Field, Collapse to and Expand to a field). `PivotDefinition.showExpandButtons: false` hides the buttons, and XLSX files keep it as `showDrill`. Typing over an item's label names the item, and over Row Labels, Column Labels or a field's caption renames it. Show Details, the PivotTable menu and Generate GetPivotData read every report layout. On a phone the field list opens only from Show Field List, so selecting a pivot cell leaves the sheet in view.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot IDs take at most 128 characters, as table, chart and hyperlink IDs do; a longer one fails validation with `invalid-value` at `pivots[i].id`. Shorten longer pivot IDs before loading the document.

- [#1494](https://github.com/chh-ay/sheetwrite/pull/1494) [`f5374ed`](https://github.com/chh-ay/sheetwrite/commit/f5374ed13db805cb3a5e3a9ee876afd8783b833c) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables answer the mouse and the keyboard as Excel's do. Double-click a value for Show Details: a new sheet, left of the pivot's, lists the source rows behind it as a table, in one undo step; `enableShowDetails: false` on a pivot (Excel's Enable Show Details, XLSX `enableDrill`) turns it off. Double-click a field's or a value's caption for its settings; a double-click never opens the cell editor on a pivot. Right-click a pivot cell for Excel's PivotTable menu instead of the cell menu: Copy, Format Cells, Number Format, Refresh, Sort, Filter (Clear Filter From, Keep Only Selected Items, Hide Selected Items), Subtotal "Field", Move, Remove "Field", Summarize Values By, Show Details, Field Settings or Value Field Settings, and Show or Hide Field List; Insert, Delete and Clear Contents, which a pivot's output refuses, are not offered. Typing over a value field's caption renames it. While entering a formula, pointing at a pivot value inserts `GETPIVOTDATA(...)` for it, as Excel's Generate GetPivotData does; `GridConfig.generateGetPivotData: false` inserts the plain reference. Context menu rows can show a check mark with `ContextMenuItem.checked`.

- [#1579](https://github.com/chh-ay/sheetwrite/pull/1579) [`94394cb`](https://github.com/chh-ay/sheetwrite/commit/94394cb6d83111b203caa1c93590f3375d77f1c8) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing the name of another item of the same field over a pivot item's label moves that item there, as in Excel, and the field keeps the order as `PivotFieldSettings.itemOrder` until a sort replaces it. XLSX files keep the order as Excel's manual item order, which import now reads instead of keeping such pivots as opaque parts. Expand, or a double-click, on an item of the innermost field opens Excel's Show Detail dialog, which adds the chosen field as the innermost field, shown under that item only.

- [#1537](https://github.com/chh-ay/sheetwrite/pull/1537) [`c6daa87`](https://github.com/chh-ay/sheetwrite/commit/c6daa873455303e13cf7168a8613d5f6e7a06e92) Thanks [@chh-ay](https://github.com/chh-ay)! - A PivotTable change made in the UI (PivotTable Fields, the PivotTable dialogs, Refresh) whose output lands on cells with data asks, as Excel does, "There's already data in Sheet1!$A$3:$C$20. Do you want to replace it?" instead of showing `#SPILL!`. OK replaces the cells in the change's undo step; Cancel reverts the change. An output over another PivotTable is refused with Excel's message. Changes made through the API keep `#SPILL!`.

- [#1543](https://github.com/chh-ay/sheetwrite/pull/1543) [`5a020a4`](https://github.com/chh-ay/sheetwrite/commit/5a020a438227f4318c291d68d1e2c92d8f89d679) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables lay out like Excel's report layouts. `PivotDefinition.layout` adds `"outline"`; `subtotals` takes `"top"` or `"bottom"`, and a subtotal at the bottom reads "<item> Total" (also in tabular form, which said "Total"); `repeatLabels` and `blankRows` are Excel's Repeat All Item Labels and Blank Rows; `fields` holds each field's Field Settings (custom name, Subtotals Automatic or None, layout, subtotals at the top, repeated labels, a blank line after each item, a page break after each item); `valuesOnRows` and `valuesPosition` move Σ Values to the rows; `emptyCellText`, `errorText` and `compactIndent` are PivotTable Options' "For empty cells show", "For error values show" and "When in compact form indent row labels"; `showFieldHeaders`, `rowHeaderCaption` and `columnHeaderCaption` set the header captions; `itemNames` renames items and `collapsed` collapses them. A field in the Filters area shows as a report filter row above the report, with "(All)", its one item or "(Multiple Items)" and a dropdown to pick items. An empty item shows as "(blank)", listed last, and an outer column item labels only the first column of its block. An empty pivot reserves Excel's 18 × 3 placeholder box. `PivotResultView.pageRows` counts the report filter rows, which `headerRows` includes.

- [#1523](https://github.com/chh-ay/sheetwrite/pull/1523) [`f072a97`](https://github.com/chh-ay/sheetwrite/commit/f072a971b652be45a171eff4ff7477f970550ea2) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot value fields add Excel's Product, StdDev, StdDevp, Var and Varp summaries (`PivotAggregation` `"PRODUCT"`, `"STDEV"`, `"STDEVP"`, `"VAR"`, `"VARP"`), captioned "StdDev of Sales" as Excel does; XLSX reads and writes them. A value-filtered pivot (Top 10 and Value Filters) updates on a source edit instead of building again: at 100,000 source rows an edit takes about 0.015 ms instead of about 50 ms.

- [#1604](https://github.com/chh-ay/sheetwrite/pull/1604) [`ec5d925`](https://github.com/chh-ay/sheetwrite/commit/ec5d92558ed11ba0fe7acff2a58bde08519988e7) Thanks [@chh-ay](https://github.com/chh-ay)! - The pivot UI is an add-on: `pivotsAddon()` from the new `@sheetwrite/core/pivots` entry point, installed with `initSheetwrite({ addons: [pivotsAddon()] })`, gives grids the PivotTable Fields panel, the PivotTable menu, the field and +/- buttons, Show Details, typed item names, GETPIVOTDATA pointing, the pivot dialogs, the PivotTable Analyze and Design tabs, Insert › PivotTable, Recommended PivotTables, PivotChart, Insert › Slicer and Timeline, the Slicer and Timeline tabs, a PivotChart's field buttons and the data model's panels. Pivots compute, display, undo, sync and round-trip through XLSX without it, slicers and timelines still show and filter, and a page that edits no pivots no longer carries the pivot UI in its first load.
  
  Migration: in an app that edits pivots, `import { pivotsAddon } from "@sheetwrite/core/pivots"` and add `pivotsAddon()` to `initSheetwrite({ addons })`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#2011](https://github.com/chh-ay/sheetwrite/pull/2011) [`9689711`](https://github.com/chh-ay/sheetwrite/commit/968971183fe0a7e8aefdb51234044638fb90a0bb) Thanks [@chh-ay](https://github.com/chh-ay)! - Data sources no longer carry a protocol number. `DataSourceCapabilities` is `{ columns: "windowed" | "full-width" }`, pages are `{ start, columns, rows, revision? }`, and requests no longer have a `protocol` field. Remove `protocol: 2` from your capabilities and pages: TypeScript flags it in the capabilities, while a page that still has it compiles and the field is ignored. The `datasource-protocol-2-required` failure is gone, and a page without `rows` and `columns` arrays fails with `datasource-page-shape-invalid` instead of `datasource-page-not-protocol-2`.
  
  `legacyFullWidthDataSource`, `LegacyRowLoader` and `LegacyRowPage` are removed. Write the data source directly: `{ capabilities: { columns: "full-width" }, getRows }`, where `getRows(request)` resolves `{ start, columns: request.columns, rows }` and each row holds a value for every key in `request.columns`.

- [#1601](https://github.com/chh-ay/sheetwrite/pull/1601) [`9872662`](https://github.com/chh-ay/sheetwrite/commit/9872662476d71d1c11edb1395dba3391eb0e6ae4) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** the sheet tab variables deprecated in 0.7.2, `--sheetwrite-tab-font`, `--sheetwrite-tab-hover-bg` and `--sheetwrite-tab-active-bg`, are removed and no longer do anything. With none of them set, the tabs look as before.
  
  Migration: set the general widget tokens on the tab bar instead: `--sheetwrite-widget-font`, `--sheetwrite-menu-hover` and `--sheetwrite-widget-selection` on `.sheetwrite-tabbar` (`.sheetwrite-shell-bottom-row` in the spreadsheet shell). See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1541](https://github.com/chh-ay/sheetwrite/pull/1541) [`33f4de5`](https://github.com/chh-ay/sheetwrite/commit/33f4de580d1da41fa019a3fc5723c5681d26619d) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon shows Excel's KeyTips. Press and release Alt (Option on a Mac, as Excel for Mac offers) and each tab shows its letter: F File, H Home, N Insert, M Formulas, A Data, R Review and W View. A tab's letter shows its commands' letters, and a command's letter runs it or opens its menu, as in Excel: Alt, H, B opens Borders and Alt, H, A, C centers the selection. Escape steps back one level, and a click anywhere hides them. In a narrow window, a collapsed group shows a Z KeyTip that opens it (Alt, H, ZF, B). Alt shortcuts such as Alt+Enter keep working, and the KeyTips code loads on the first press.

- [#1922](https://github.com/chh-ay/sheetwrite/pull/1922) [`5a2c482`](https://github.com/chh-ay/sheetwrite/commit/5a2c4824fd6bb1b5e8bcbcdbf18cbe32c5100868) Thanks [@chh-ay](https://github.com/chh-ay)! - An optional checkbox column for picking rows. `rowSelection: true` puts a checkbox before each row number and a select-all box in the corner, whose menu offers Select visible rows, Select all rows and Clear selection. Checks stay on their sheet rows through sorts, filters, hidden rows and row inserts or deletes; read and set them with `getSelectedRows`, `setSelectedRows`, `selectAllRows` and `clearRowSelection`, and follow them with the `row-selection-change` event (`onRowSelectionChange` in the adapters). The checkboxes work from the keyboard and with a screen reader, and the whole row header is the target on a touch screen.

- [#1516](https://github.com/chh-ay/sheetwrite/pull/1516) [`80a56f1`](https://github.com/chh-ay/sheetwrite/commit/80a56f1d541e14750551f5e15086760cea82aed2) Thanks [@chh-ay](https://github.com/chh-ay)! - A `set` operation without a `style` keeps the cell's style, as entering a value or formula does in Excel, so a formula written through `grid.applyTransaction` over a `mmm yyyy` cell shows a date instead of a serial. Pass `style: {}` to remove the style with the write; a `set` with a style still replaces it. See "Upgrade to 0.8.0".

- [#1551](https://github.com/chh-ay/sheetwrite/pull/1551) [`3ed0866`](https://github.com/chh-ay/sheetwrite/commit/3ed08660cbee71e2d22be6962a1d6c61f925e25e) Thanks [@chh-ay](https://github.com/chh-ay)! - A right-to-left sheet (`Sheet.rightToLeft`, XLSX `<sheetView rightToLeft="1">`) shows as Excel shows it, and **Page Layout › Sheet Right-to-Left** turns it on and off:
  
  - Column A is at the right edge, the row numbers on the right and the vertical scroll bar on the left. Frozen panes, the selection, the fill handle, filter buttons, list arrows, notes, charts and the cell editor follow the mirrored cells, and pointer, touch and Right and Left Arrow move toward the screen side they name.
  - Text, charts and custom cell renderers draw as on any sheet. General alignment puts numbers at the left of a right-to-left sheet's cells, and on every sheet aligns text by its first letter's direction, so Hebrew and Arabic text sits at the right, as in Excel.
  - `grid.actions.sheetRightToLeft()` runs the command; its command state is `sheetRightToLeft`. Like the sheet's zoom it is view state and takes no undo step.
  - The selected ribbon tab always shows its whole name: when it alone does not fit, as Page Layout on a phone, the compact ribbon's Shortcuts button gives way to it; File › Options › Keyboard Shortcuts opens the same panel.

- [#1700](https://github.com/chh-ay/sheetwrite/pull/1700) [`294cb72`](https://github.com/chh-ay/sheetwrite/commit/294cb723d2ef3c4f3b53618bfe3363f4a5a61f61) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting and AutoFill take Excel's custom lists. The Sort dialog's Order list ends in Custom List…, which opens Excel's Custom Lists dialog with the built-in day and month lists and the user's own: text in the chosen list sorts in its order before every other value, or after them in reverse. A sort key's new `customList` does the same in code and exports to XLSX. `config.customLists` holds the user's lists, which AutoFill continues too, and the `custom-lists-change` event (`onCustomListsChange` in the adapters) reports the lists the user adds, edits or deletes. AutoFill also takes the letter case of a list entry from its first two letters, as Excel does: `mOn` fills `tue`, `MOn` fills `TUE`.

- [#1855](https://github.com/chh-ay/sheetwrite/pull/1855) [`306dd3d`](https://github.com/chh-ay/sheetwrite/commit/306dd3dca8790e0fcc4e1f25ab2f996c75d77dde) Thanks [@chh-ay](https://github.com/chh-ay)! - `SheetwriteStore#cellValues(range)` reads the result of every cell in a range, row by row, as an iterator of `{ row, col, value }`. It reads 4,096 rows from the engine at a time as you iterate, so `.filter()`, `.map()` and `.take()` stop reading once they have enough:
  
  ```ts
  // Before: one engine call per cell
  const large = [];
  for (let row = 0; row < rowCount && large.length < 10; row++) {
    const value = store.getCell({ sheet, row, col: 1 }).resolved;
    if (typeof value === "number" && value > 1_000) large.push(row);
  }
  
  // After
  const large = store
    .cellValues({ sheet, start: { row: 0, col: 1 }, end: { row: rowCount - 1, col: 1 } })
    .filter((cell) => typeof cell.value === "number" && cell.value > 1_000)
    .take(10)
    .map((cell) => cell.row)
    .toArray();
  ```
  
  On a million rows, a full column read takes about a quarter of the time of a `getCell` loop, and reading the first 100 rows reads only the first 4,096. An edit made while you iterate shows in the rows read after it, and the result can be read once. To copy a whole range into arrays, `getDataWindow` is faster.

- [#1499](https://github.com/chh-ay/sheetwrite/pull/1499) [`084620e`](https://github.com/chh-ay/sheetwrite/commit/084620edc0b338c5444605c8b13a339c98319159) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** sync, collaboration and rebase move to their own entry point, `@sheetwrite/core/sync`. `SyncCoordinator`, `CommentCoordinator`, `PresenceCoordinator`, `rebaseDocumentOperations`, `SyncProtocolError`, `SyncPendingCapacityError`, `DEFAULT_SYNC_COORDINATOR_LIMITS` and their types are no longer exported from `@sheetwrite/core`, so a grid that does not sync never loads this code.
  
  Migration: import these names from `@sheetwrite/core/sync` instead, for example `import { SyncCoordinator } from "@sheetwrite/core/sync";`. Their behavior is unchanged. The persistence contract (`PersistenceAdapter`, `MemoryPersistenceAdapter`, `PendingCommit`, `VersionedOperation`, `RemoteOperationSource`) stays in `@sheetwrite/core`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1539](https://github.com/chh-ay/sheetwrite/pull/1539) [`f452b5c`](https://github.com/chh-ay/sheetwrite/commit/f452b5c93bdf9677d52bfde28efae6438bdb051f) Thanks [@chh-ay](https://github.com/chh-ay)! - Give each table its own AutoFilter, as Excel does: filter buttons on its header row with the AutoFilter dropdown, filters that hide only its data rows beside the worksheet AutoFilter, Table Design › Filter Button and Data › Filter, Clear and Reapply in a table, and the filters in XLSX in the table part's `autoFilter`. A table column's filter is `WorkbookTableColumn.filter`. `ColumnFilter`, `CustomColumnFilter`, `FilterCondition` and `DynamicDateFilter` are still exported from `@sheetwrite/core`.

- [#1530](https://github.com/chh-ay/sheetwrite/pull/1530) [`e2c42c7`](https://github.com/chh-ay/sheetwrite/commit/e2c42c76297c11b97e4690692db5107261568e55) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing an error constant into a cell stores an error value, as in Excel. `#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!` and `#N/A`, in any letter case, are errors to formulas: `ISNA` is `TRUE` for a typed `#N/A`, `SUM` returns it, and the status bar counts it as an error. A leading apostrophe or the Text format keeps the entry as text, and Excel's newer errors, such as `#SPILL!`, stay text when typed. Copy and paste, Paste Values, the fill handle, Ctrl+D, undo and snapshots keep a typed error an error, and the editor opens it as typed.
  
  **Migration:** `CellValue` has a fourth kind, `{ kind: "error", error: CellErrorCode }`, so a `switch` or `if` chain over `CellValue.kind` needs an `error` case. `CELL_ERROR_CODES` lists the seven codes. `ResolvedCell.error` names the error constant a cell holds; its `resolved` is still the error's text. A packed `setBlock` names its error cells in `block.errors` (`[offset, error]` pairs), and `ClipboardWindowView.errors` lists them in a clipboard read. Snapshots keep `schemaVersion: 1`; a snapshot that holds a typed error is refused by an older Sheetwrite, which names the cell value it cannot read.

- [#1728](https://github.com/chh-ay/sheetwrite/pull/1728) [`c8d8668`](https://github.com/chh-ay/sheetwrite/commit/c8d86683c28689c644f4bd74898bb7677e5d9314) Thanks [@chh-ay](https://github.com/chh-ay)! - Dialogs share one anatomy. The title is a 16 px heading over the body with no rule between them, the close button is compact in the header's corner, the body and the buttons sit 20 px from the sides (16 px on a phone), and OK, Cancel and the other answers share one width. Field labels take the secondary ink and section headings the strong weight.
  
  On a phone a large dialog (Format Cells, the Rules Manager, Sort, Data Validation) is a sheet from the bottom edge, as tall as its content up to the screen, so a short dialog leaves the grid in view; past the screen's height the body scrolls between the header and the buttons.
  
  Format Cells' tabs are an underline strip (`.sheetwrite-dialog-tabs`, `.sheetwrite-dialog-tab`) instead of a segmented control: each label stays on one line, and on a narrow screen the strip scrolls and keeps the shown tab in view. A host that styled the tabs through `.sheetwrite-segmented` restyles them through the new classes.
  
  The Rules Manager's list and Sort's levels share the list anatomy: a frame with no padding of its own, the same cell padding on every row and the header, and full-bleed dividers, so the header sits as far from the first row as each row from the next. The Rules Manager's Format and Stop If True columns are centred under their headers.

- [#1736](https://github.com/chh-ay/sheetwrite/pull/1736) [`74b5f70`](https://github.com/chh-ay/sheetwrite/commit/74b5f70634c25b11107017aae743191a15eb2d8b) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's and the toolbar's labels are regular weight, as Excel's, and the selected tab stays strong. Menus lead with their labels: every menu's icons and submenu arrows are muted, as the context menu's icons and shortcut hints already were. A dropdown list marks the chosen option with its check only; the fill follows the pointer and the keyboard. Hosts can restyle tooltips through `--sheetwrite-tooltip-bg`, `-fg` and `-radius`, and the ribbon's group names through `--sheetwrite-ribbon-caption-size`, which also sizes the panel.

- [#1743](https://github.com/chh-ay/sheetwrite/pull/1743) [`35296b2`](https://github.com/chh-ay/sheetwrite/commit/35296b2a76ddbe604951d651a556be2213c02175) Thanks [@chh-ay](https://github.com/chh-ay)! - Panels and dialogs share one list anatomy (`.sheetwrite-list`, `.sheetwrite-list-row`): a framed list of rows, each a leading icon or sample, a name over secondary text, and trailing controls. The Name Manager and the data model panel list their names, tables and relationships this way; a press on a row edits it, and its form opens inside the selected row. The PivotTable field list, Find All's results, Custom Lists and the other dialog lists, and the keyboard shortcuts table take the same frame, padding, dividers and selection tint. On a phone, rows are compact two-line rows at least a whole touch target tall: Find All shows each value over its cell and formula, and formula AutoComplete shows each function's description under its name. Hosts can restyle lists through `--sheetwrite-list-radius`, `--sheetwrite-list-row-height` and `--sheetwrite-list-selected-bg`.

- [#1705](https://github.com/chh-ay/sheetwrite/pull/1705) [`9fe0c83`](https://github.com/chh-ay/sheetwrite/commit/9fe0c830984fc28d7657654ac7eaa16cf7a27128) Thanks [@chh-ay](https://github.com/chh-ay)! - The shared controls take the token tiers' states. A button is a quiet outline on a slightly raised face, with medium-weight text and distinct hover and pressed fills; primary and danger buttons darken on hover and press. Fields and selects keep a 3:1 bottom edge under a lighter frame. A pressed toggle, a selected segment or a selected chip shows the accent tint and ink with one accent hairline, so it no longer looks like the focus ring. Disabled controls take the disabled colours instead of fading to half opacity, so a disabled primary button still reads as a button. Menu and list rows are 28 px (24 compact, the target on touch).
  
  Hosts can restyle one component through its hooks: `--sheetwrite-button-*` (height, padding, radius, background and its states, border, text), `--sheetwrite-button-primary-*`, `--sheetwrite-input-*`, `--sheetwrite-checkbox-size` and `-radius`, and `--sheetwrite-menu-row-height`, `-radius` and `-padding`. `--sheetwrite-menu-disabled-opacity` now defaults to `1`: disabled context-menu rows take the disabled text colour, and a host that wants them faded as well sets it.

- [#1704](https://github.com/chh-ay/sheetwrite/pull/1704) [`53be931`](https://github.com/chh-ay/sheetwrite/commit/53be931fb55dffaf8cd8015afc6591053d0f6d75) Thanks [@chh-ay](https://github.com/chh-ay)! - The stylesheet's tokens come in tiers. Every space and corner is a step of one unit, `--sheetwrite-unit` (4 px at a 13 px font): spaces of 2 to 24 px and corners of 2, 4, 6 and 8 px by role (marks, controls, frames and overlays: dialogs and menus are 8 px, where they were up to 19), with controls at the targets (24 px compact, 32 px standard). The type scale has named steps (11, 12, 13, 14 and 16 px at a 13 px body) and weights, every colour role has its hover, pressed, selected, on and disabled state, and the dark theme mixes the states stronger. Elevations are a contact shadow, an ambient one and a faint ring.
  
  Breaking, for hosts that set the CSS inputs (the framework packages re-export core's stylesheets):
  
  | 0.7 | 0.8.0 |
  | --- | --- |
  | `--sheetwrite-py`, `--sheetwrite-px` | `--sheetwrite-unit`; `data-density="compact"` for 24 px controls |
  | `--sheetwrite-radius-policy` | `--sheetwrite-radius-scale`, or `--sheetwrite-radius-mark`, `-control`, `-frame`, `-overlay` |
  | `--sheetwrite-type-ratio` | nothing: fixed steps from `--sheetwrite-font-size` |
  | `data-size="sm"` | `data-density="compact"` |
  | `--sheetwrite-space-1`…`-8`, `--sheetwrite-inset` | `--sheetwrite-space-xs`, `-sm`, `-md`, `-lg`, `-2xl`, `-3xl` |
  | `--sheetwrite-text-xs`…`-xl`, `--sheetwrite-line-height` | `--sheetwrite-text-caption`, `-label`, `-body`, `-subtitle`, `-title`, `--sheetwrite-leading-tight` |
  | `--sheetwrite-control-height`, `--sheetwrite-chip-min`, `--sheetwrite-check-size` | `--sheetwrite-size-control`, `--sheetwrite-size-compact`, `--sheetwrite-size-check` |
  | `--sheetwrite-color-ink`, `-line`, `-raised`, `-muted` | `--sheetwrite-color-text`, `-border-subtle`, `-surface-subtle`, `-text-tertiary` |
  | `--sheetwrite-color-hover`, `-active`, `-selected`, `-pressed` | `--sheetwrite-color-fill-hover`, `-fill-pressed`, `-fill-selected`, `-fill-on` |
  | `--sheetwrite-color-edge`, `-edge-hover`, `-disabled` | `--sheetwrite-color-border-strong`, `-border-strong-hover`, `-border-disabled` |
  | `--sheetwrite-color-on-accent`, `-on-danger`, `-danger-ink`, `-accent-active` | `--sheetwrite-color-text-on-accent`, `-text-on-danger`, `-text-danger`, `-accent-pressed` |
  | `--sheetwrite-shadow-sm`, `-md`, `-lg`, `--sheetwrite-ease` | `--sheetwrite-elevation-1`, `-2`, `-3`, `--sheetwrite-ease-standard` |
  
  The upgrade guide has the full table and an example.

- [#1849](https://github.com/chh-ay/sheetwrite/pull/1849) [`100d517`](https://github.com/chh-ay/sheetwrite/commit/100d517dbba516b67517db5d0568e7768119bdb7) Thanks [@chh-ay](https://github.com/chh-ay)! - Grids, headless workbooks, spreadsheet shells, sync and collaboration sessions, pending-commit storage and history archives work with `using` declarations. `Grid` (also as the framework adapters re-export it), `SpreadsheetShell`, `SheetwriteStore`, `SyncCoordinator`, `PresenceCoordinator`, `CommentCoordinator`, `IndexedDbPendingCommitStorage` and `HistoryArchive` have a `[Symbol.dispose]()` that calls their `destroy()`, `dispose()`, `close()` or `releaseMemory()`, so the resource is freed when the block ends, also when a line in it throws:
  
  ```ts
  // Before: a throw between the two lines leaked the store's WASM memory.
  const store = SheetwriteStore.fromSnapshot(snapshot);
  check(store);
  store.dispose();
  
  // After
  using store = SheetwriteStore.fromSnapshot(snapshot);
  check(store);
  ```
  
  In TypeScript, `using` needs `"ESNext.Disposable"` (or `"ESNext"`) in `lib`, or `@types/node`. The existing methods are unchanged, and code that does not use `using` needs no change.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Number, date, time and text-length validation conditions no longer take `min` and `max`; their bounds are a `comparison` only. Write `{ kind: "number", min: 1, max: 10 }` as `{ kind: "number", comparison: { operator: "between", min: 1, max: 10 } }`, a lone `min` as `comparison: { operator: "greaterThanOrEqual", value: min }` and a lone `max` as `comparison: { operator: "lessThanOrEqual", value: max }`. TypeScript points at each one, and a document or operation that still has `min` or `max` fails validation with `invalid-value` at `condition.min` or `condition.max`. A condition without a `comparison` takes any value of its kind. XLSX import now gives every rule its `comparison` with Excel's operator, so a rule Excel stores as "between" or "equal to" reads back as that operator.

- [#1552](https://github.com/chh-ay/sheetwrite/pull/1552) [`860f2ef`](https://github.com/chh-ay/sheetwrite/commit/860f2ef3b206575938281dfde82a518624060aa0) Thanks [@chh-ay](https://github.com/chh-ay)! - View › Split divides the window into up to four panes that scroll on their own, as Excel's Split does. The bars go above and left of the active cell, or split the window into four equal panes from its top-left cell. Drag a bar to move it; drag it out of the cells or double-click it to remove it. The panes above and below a bar share columns, and those left and right of it share rows. A click makes a pane active: the active cell, the editor and the keyboard's scrolling go there, and selections, search matches and notes show in every pane. The wheel scrolls the pane under the pointer; on touch a split shows but its bars do not move, as in Excel's phone and tablet apps.
  
  `grid.actions.toggleSplit()` runs the command, and `getCommandState("split")` reports it. Splitting and freezing are exclusive, as in Excel: Freeze Panes over a split freezes at the split. The split is `Sheet.split`, view state like the active cell: `exportSnapshot()` and XLSX export write each sheet's current split, including the bottom-right pane's first cell, and no undo step records it. A split's panes reuse the frozen-pane paint path, and the bars' code loads only when a sheet shows a split.

- [#1504](https://github.com/chh-ay/sheetwrite/pull/1504) [`d8959a4`](https://github.com/chh-ay/sheetwrite/commit/d8959a45ebc6bba6fe0263ba6bd1280663546405) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep the workbook default font, as Excel does. XLSX import reads the font of Excel's Normal cell style (for example Aptos Narrow 11 from Excel 365, Arial 10, or 等线 11 and 宋体 11 from Chinese-locale Excel and WPS) into the new snapshot field `workbook.defaultFont` (`WorkbookFont`: `fontFamily` and `fontSize` in CSS pixels), and export writes it back as the Normal font and for every cell font without its own family or size, instead of Calibri 11. The grid draws cells without their own font, the headers and the editor in it, with fallbacks of close metrics for browsers that lack the font, and `Theme.font` stays the font of workbooks without one. Column widths are converted with the default font's digit width, so columns of a CJK workbook keep their width in Excel, and the default row height follows the font. Snapshots, sync and version history keep the field. A workbook without a default font still exports in Calibri 11.

- [#1575](https://github.com/chh-ay/sheetwrite/pull/1575) [`51e4f2d`](https://github.com/chh-ay/sheetwrite/commit/51e4f2daf2562e143a61d35b5816342f19b86f90) Thanks [@chh-ay](https://github.com/chh-ay)! - Worksheets hold Excel's slicers and timelines as `Sheet.slicers`: floating objects anchored like charts that filter the PivotTables they connect to (Report Connections), which must share a data source. A slicer's selection is the keep-list of its field on those PivotTables and a timeline's is the date range of its field (`PivotDefinition.dateFilters`), so a slicer shows a filter set from a PivotTable's dropdown and the other way round. `grid.setSlicer`, `grid.removeSlicer` and `grid.getSlicers` change and read them, and `grid.setSlicerSelection` selects items, or the first and last day of a timeline, on every connected PivotTable in one undo step. The `setSlicer` and `removeSlicer` operations synchronize and rebase like chart operations, row and column edits move slicers with their cells, a sheet copy copies them with new names, and version history restores them.

- [#1577](https://github.com/chh-ay/sheetwrite/pull/1577) [`925b565`](https://github.com/chh-ay/sheetwrite/commit/925b5654c46feaf0c10ee5400ff401b3b4effde9) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid shows worksheet slicers and timelines as floating objects, as Excel does. A slicer lists its field's items as buttons: a click keeps one item, a Ctrl+click or Multi-Select adds or removes one, and Clear Filter removes the filter. Items with no data are dimmed, hidden or shown, as Slicer Settings choose. A timeline shows its dates as a band of years, quarters, months or days; a click or drag selects a span. Insert › Slicer and Insert › Timeline open Excel's dialogs. The Slicer and Timeline tabs hold Report Connections, Slicer Settings, the caption, the styles, the columns and the button size. PivotCharts show their field buttons. On touch, slicer buttons are at least 44 px tall.

- [#1546](https://github.com/chh-ay/sheetwrite/pull/1546) [`3576bfb`](https://github.com/chh-ay/sheetwrite/commit/3576bfb5fd83cfabd6bdc47a65ed6d1b5885d218) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX files keep Excel's formatting and sheet views that import used to drop with a warning, and export writes them back as Excel wrote them:
  
  - **Underlines.** `CellStyle.underline` takes Excel's Double, Single Accounting and Double Accounting underlines as `"double"`, `"singleAccounting"` and `"doubleAccounting"`; `true` stays Single.
  - **Diagonal borders.** `CellBorders.diagonal` is Excel's diagonal line, with `up` and `down` for the corners it runs between.
  - **Pattern and gradient fills.** `CellStyle.patternStyle` and `patternColor` are Excel's 17 pattern styles in their pattern color over `backgroundColor`, and `CellStyle.gradientFill` is Excel's Fill Effects gradient, linear or path. Fill Color and No Fill replace a pattern or a gradient, as in Excel.
  - **Sheet views.** `Sheet.zoom`, `Sheet.rightToLeft` and `Sheet.split` keep each sheet's zoom, Sheet Right-to-Left and split panes. They are view state, saved with the sheet as `activeCell` is.
  - **Print areas and titles.** `_xlnm.Print_Area` and `_xlnm.Print_Titles` import as the sheet-scoped names `Print_Area` and `Print_Titles`, as Excel's Name Manager lists them, and export as Excel's names again.
  
  Snapshots and the document protocol carry the new fields, so a host can read and set them.

### Patch Changes

- [#1496](https://github.com/chh-ay/sheetwrite/pull/1496) [`c05462b`](https://github.com/chh-ay/sheetwrite/commit/c05462bd06cfa16b0b22b01eec316d717eb71477) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid opens with an active cell, as Excel does, so commands that need a selection, such as Data Validation, work before the first click. Each sheet opens on the cell it was saved with, else on its top-left cell, and opening the grid does not take the page's focus. The saved cell is `Sheet.activeCell`: XLSX import reads Excel's `<selection activeCell>` from the sheet view's active pane, and `grid.exportSnapshot()` and an XLSX export of the grid write each sheet's current active cell. It is view state: moving the selection is no document change, so it makes no undo step and no collaborator sees it.
  
  Frozen rows and columns stay in the grid's accessibility tree however far the other cells scroll, as they stay on screen.

- [#1876](https://github.com/chh-ay/sheetwrite/pull/1876) [`d49e1bd`](https://github.com/chh-ay/sheetwrite/commit/d49e1bd1850bde554dffb2c8c4d03a7085a3a16b) Thanks [@chh-ay](https://github.com/chh-ay)! - The active sheet tab's label takes the accent's text colour, so it keeps 4.5:1 contrast on the tab's tint. With the default theme's blue it read 4.29:1.

- [#2013](https://github.com/chh-ay/sheetwrite/pull/2013) [`2beac56`](https://github.com/chh-ay/sheetwrite/commit/2beac5616ca8ec871cb6b96d665cbaa806987bb4) Thanks [@chh-ay](https://github.com/chh-ay)! - The active sheet tab always shows whole between the tab strip's scroll arrows: a name too long for the room ends in an ellipsis, beside the tab's ⋯ button, instead of running under the leading arrow. The grid's tab bar also no longer shows parts of tabs in its side padding, beside the leading arrow or past the + button.

- [#1881](https://github.com/chh-ay/sheetwrite/pull/1881) [`09d7ad0`](https://github.com/chh-ay/sheetwrite/commit/09d7ad0053575c800392f4fbb5e53f3e101379c1) Thanks [@chh-ay](https://github.com/chh-ay)! - When the code for AutoComplete and Pick From Drop-down List fails to load, for example offline or across a deploy, the next edit loads it again. Before, one failed load turned both off until the page reloaded.

- [#1565](https://github.com/chh-ay/sheetwrite/pull/1565) [`ed54849`](https://github.com/chh-ay/sheetwrite/commit/ed548496a7f511eef128100d0e42d680125cdc9e) Thanks [@chh-ay](https://github.com/chh-ay)! - A border without a color of its own draws in the theme's new `automaticBorder` color (`--sheetwrite-automatic-border`), Excel's Automatic: black on a light sheet, as before, and light on the dark theme, where it used to draw black and all but vanish. A border with a color keeps it.

- [#1732](https://github.com/chh-ay/sheetwrite/pull/1732) [`5258fcb`](https://github.com/chh-ay/sheetwrite/commit/5258fcbb98a9a0e8368aed62ba291c2bbaf0b04c) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes draw as Excel's do. An automatic value axis leaves 5% of the data's span past each end before rounding to its major unit (a maximum of 8 gets an axis to 9, as in Excel), ticks sit as close as Excel's, the category axis line is light grey, and category labels sit next to the zero line when values go negative. Area charts fill opaquely and put their points on the tick marks, edge to edge; Axis position › On tick marks (`ChartAxis.onTickMarks`) sets it on line and area charts. Dates on the category axis make a date axis that places each point by its date, a slot per day, month or year, as Excel's Automatic axis does; Axis Type (`ChartAxis.type`) picks Text axis or Date axis.
  
  Chart Elements › Axes and Quick Layouts 2, 8 and 11 delete axes (`ChartAxis.hidden`), Format Data Series › Series Options sets Gap Width and Series Overlap (`gapWidth`, `overlap`), and line charts get Excel's Quick Layout 12. XLSX writes and reads them as `c:delete`, the value axis's `c:crossBetween`, `c:gapWidth` and `c:overlap` (a bar chart without them draws at Excel's 150 and 0) and `c:dateAx` with `c:auto`.

- [#1716](https://github.com/chh-ay/sheetwrite/pull/1716) [`849ff21`](https://github.com/chh-ay/sheetwrite/commit/849ff21b91b81bda3a20e433c9d968ee7a51cf82) Thanks [@chh-ay](https://github.com/chh-ay)! - Bar charts put the first category next to the origin, at the bottom, and draw each category's first series lowest, as Excel does; their legend and data table already listed the series bottom up. Format Axis › Categories in reverse order (`ChartAxis.reverse` on the category axis) runs the categories from the far end, moving the value axis to the top of a bar chart or the right of a column, line or area chart, with the bars, legend and data table following. XLSX writes and reads it as the category axis's `c:orientation val="maxMin"`, with the value axis's `c:axPos` at the far end, as Excel saves it.

- [#1708](https://github.com/chh-ay/sheetwrite/pull/1708) [`21a8ce8`](https://github.com/chh-ay/sheetwrite/commit/21a8ce895f3ac77a90eaae1fd43de2eb57723c8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel draws an exported chart as Sheetwrite draws it. XLSX export used to leave out elements whose absence Excel reads its own way, so Excel smoothed line and scatter series, gave them automatic markers and a 3 pt line, drew a line through scatter points, drew negative bars without their fill, rounded the chart's corners and put a legend without a position on the right. The writer now writes each series's `c:smooth`, its marker (`c:symbol val="none"` on a line series without markers), its line width, no line on a scatter series without one, `c:invertIfNegative`, `c:roundedCorners`, the bar layout and the legend position Sheetwrite draws.
  
  Column and bar charts lay their bars out as Excel's default does, at a gap width of 219% and a series overlap of -27%, and a scatter series without a marker draws Excel's automatic 5 pt circle. On import, a line or scatter series without `c:marker` gets automatic markers, as Excel draws it.

- [#1713](https://github.com/chh-ay/sheetwrite/pull/1713) [`9ee9115`](https://github.com/chh-ay/sheetwrite/commit/9ee91153c0c7ff7b41200a3235599f4836580d3e) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart legends look and behave like Excel's. Each entry's key follows its series: a line, with the series's marker, for a line series; the marker for a scatter series; a 7 px square for columns, bars, areas and slices. Entries use Excel's 9 pt text and spacing, and a top or bottom legend that does not fit on one row wraps into centred columns of equal width. A bar chart lists its series bottom up, as its bars stack.
  
  The legend gains Excel's Top Right position (`legend: "topRight"`), Format Legend › Show the legend without overlapping the chart (`legendOverlay`), and deleted entries (`deletedLegendEntries`), all in the new Format Legend pane and in XLSX as `c:legendPos val="tr"`, `c:overlay` and `c:legendEntry`. An XLSX export of a store caches each chart series's name, categories and values, as Excel's save does; Excel applies a deleted legend entry only with the cache.

- [#1724](https://github.com/chh-ay/sheetwrite/pull/1724) [`b3e516c`](https://github.com/chh-ay/sheetwrite/commit/b3e516ca7713df95f0cfc36c0971050a5afa3d2f) Thanks [@chh-ay](https://github.com/chh-ay)! - Line and scatter series draw with Excel's defaults and offer Excel's line and marker options. A line without a width is 2.25 pt, with round caps and joins, and markers get Excel's 0.75 pt border in the series color. Format Data Series › Line adds Compound type (Simple, Double, Thick Thin, Thin Thick, Triple), Cap type, Join type and Smoothed line (`ChartLine.compound`, `cap`, `join`, `ChartSeries.smooth`); smoothed lines run in the curves Excel draws. Marker Options offers Automatic, None or Built-in with its Type and Size, and the marker gets its own Fill and Border (`ChartMarker.fill`, `line`). The Dash marker draws as Excel's short bar. XLSX writes and reads them as `a:ln`'s `cap`, `cmpd` and join element, `c:smooth` and the marker's `c:spPr`, and a line or scatter series without `c:smooth` imports smoothed, as Excel draws it.

- [#1815](https://github.com/chh-ay/sheetwrite/pull/1815) [`c09d346`](https://github.com/chh-ay/sheetwrite/commit/c09d34640c2971a8f7be00fc6c802fe5ac3d8910) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart series can hold its own points instead of reading cells, as Excel's Select Data takes an array constant such as `={1,2,3}`: `ChartSeries.values` and `categories` take a `ChartLiteral`, an array of numbers, text and `null` gaps. XLSX import reads an Excel chart whose series holds literal values or labels (`c:numLit`, `c:strLit`), which it used to drop, and export writes them back as literals.

- [#1748](https://github.com/chh-ay/sheetwrite/pull/1748) [`f167d68`](https://github.com/chh-ay/sheetwrite/commit/f167d68d63224af27f31132c15a58cc79ef3ddda) Thanks [@chh-ay](https://github.com/chh-ay)! - Pie and doughnut charts draw as Excel's do. A pie shows no automatic percentage labels; only data labels put text on its slices. Pies and doughnuts leave Excel's margin inside the plot area, so they draw at Excel's size, and their slices have Excel's 1.5 pt border in the background color, which the XLSX export writes in each `c:dPt` (`CHART_AUTOMATIC_SLICE_BORDER_POINTS`). A doughnut draws a ring per series, the first innermost, around Excel's 75% hole. Format Data Series › Series Options › Doughnut Hole Size (`ChartDefinition.holeSize`, 1 to 90%) sets the hole, and XLSX reads and writes it as `c:holeSize`.

- [#1741](https://github.com/chh-ay/sheetwrite/pull/1741) [`e98fd79`](https://github.com/chh-ay/sheetwrite/commit/e98fd79085ffe76578c6e284c3c8b2aaf312d942) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart text, borders and colors are Excel's. Labels, the legend and data labels are 9 pt grey (`--sheetwrite-color-text-secondary`, [#595959](https://github.com/chh-ay/sheetwrite/issues/595959) on white), the title 14 pt and axis titles 10 pt, and data labels have no outline. The chart area has a thin grey border unless its format sets another. `ChartDefinition.text`, `titleText` and `legendText`, `ChartAxis.text` and `ChartDataLabels.text` (`ChartText`: size in points, color, bold, italic) set the fonts, as Home › Font does on a selected chart element; the Format pane has a Font section for the chart area, the new Chart Title element, the axes, the legend and the data labels.
  
  Automatic series colors follow the workbook theme's accents, then Excel's darker and lighter variations of them past the sixth series. XLSX import keeps the theme part's colors in `WorkbookSnapshot.workbook.themeColors` (`WorkbookThemeColors`); a workbook without them draws Excel's default Office theme, `--sheetwrite-chart-default-1` to `-6`. Hosts recolor charts with `--sheetwrite-chart-1` to `-6`, which the stylesheet no longer declares. Export writes each chart's text as `c:txPr`, the grey gridlines, axis lines and chart area border, and a theme part for `themeColors` when no theme part was kept, so Excel draws the chart as Sheetwrite does.

- [#1813](https://github.com/chh-ay/sheetwrite/pull/1813) [`55ed695`](https://github.com/chh-ay/sheetwrite/commit/55ed69516a1f3c23eb34b0ecef2ae6a3ca9ef2d3) Thanks [@chh-ay](https://github.com/chh-ay)! - The chart panel's Chart type section is a row of icons per family, as in Excel's Change Chart Type: Column, Bar, Line, Area, Pie, Scatter, Radar and Combo. Each icon is named by its tooltip and accessible name, and the checked type's full name shows under the rows, so no type name wraps inside its button. A panel now opens on a radio group's checked control, its one tab stop, so the chart panel opens on the checked type instead of the first one.

- [#1569](https://github.com/chh-ay/sheetwrite/pull/1569) [`35b2f1e`](https://github.com/chh-ay/sheetwrite/commit/35b2f1ec4db49d635dd1fe5defc1d25e7e3c6bc3) Thanks [@chh-ay](https://github.com/chh-ay)! - A conditional format can cover several areas, as Excel's Applies to lists them: `ConditionalFormatRule.ranges` holds the areas after `range`. The rule's formulas are written for its first area's top-left cell, and top, average, duplicate and unique rules, colour scales, data bars and icon sets read all its areas together. XLSX import keeps a `sqref` with several areas as one rule and export writes the same `sqref`, where import used to split it into one rule per area. Inserting and deleting rows and columns, cutting and pasting move each area, and pasting over part of a rule keeps the rest of its areas as one rule.

- [#1485](https://github.com/chh-ay/sheetwrite/pull/1485) [`2aafa3a`](https://github.com/chh-ay/sheetwrite/commit/2aafa3ac3783b9bae872cc4e4bd347ada8ecec66) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional formats cover Excel's rule types. New predicates: `compare` (Excel's Cell Value rule with all eight operators, and numbers or formulas such as `=$B$1` as operands), `text` (does not contain, begins with, ends with), `noBlanks`, `errors`, `noErrors`, `date` (A Date Occurring), `top` (Top/Bottom N or N %), `average` (above or below, or by standard deviations), `duplicates` and `unique`. Colour scales, data bars and icon sets are drawn in the cell as Excel draws them: a two- or three-colour scale fills the cell, a data bar grows from the left or from an axis for negative numbers, and an icon from any of Excel's 20 icon sets sits at the cell's left, with custom icons and Show Value off. Top, average, duplicate and scale rules read their whole range, not only the cells on screen. A sheet holds up to 65,536 rules where it held 32 (`MAX_CONDITIONAL_FORMAT_RULES`).
  
  XLSX import reads every one of these rule types, joined to their Excel 2010 (x14) extensions, where it dropped them with a `format-loss` warning before, and export writes them back, with the x14 extension for data bars and for x14 or custom icon sets. A `cellIs` rule with `between`, `notBetween`, `notEqual`, `>=` or `<=`, or with a reference or formula as its operand, imports as `compare`.

- [#1578](https://github.com/chh-ay/sheetwrite/pull/1578) [`4bff753`](https://github.com/chh-ay/sheetwrite/commit/4bff753222494bc7e7502b66e32dc3a431533bd9) Thanks [@chh-ay](https://github.com/chh-ay)! - Home › Conditional Formatting has Excel's New Rule…, Manage Rules… and More Rules…: the New and Edit Formatting Rule dialog with Excel's six rule types and Format…, and the Conditional Formatting Rules Manager, which lists the selection's or the sheet's rules with their format and Applies to, and edits, deletes, duplicates and reorders them. The small Highlight Cells and Top/Bottom dialogs gain Custom Format….

- [#1571](https://github.com/chh-ay/sheetwrite/pull/1571) [`696645a`](https://github.com/chh-ay/sheetwrite/commit/696645af1389a267ed79368a27b6cedf817b9b5d) Thanks [@chh-ay](https://github.com/chh-ay)! - Home › Styles has Excel's Conditional Formatting menu: Highlight Cells Rules and Top/Bottom Rules with Excel's small dialogs, the Data Bars, Color Scales and Icon Sets presets, and Clear Rules from the selected cells or the whole sheet. Ribbon menus can now hold submenus: beside their row on a desktop, with Right and Left, and in the menu's place with Back on a phone or touch screen.

- [#1584](https://github.com/chh-ay/sheetwrite/pull/1584) [`5ff11da`](https://github.com/chh-ay/sheetwrite/commit/5ff11da03e49c562240ed1351153c314ce260756) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional Formatting's rule dialogs preview their rule on the sheet while they are open, as Excel does: Highlight Cells Rules and Top/Bottom Rules (Greater Than…, Top 10 Items…) and New Formatting Rule and Edit Formatting Rule show the rule as it stands over its cells on each edit, first in priority. The preview is no document change: Cancel takes it away, and OK adds the rule as one undo step.

- [#1807](https://github.com/chh-ay/sheetwrite/pull/1807) [`1a6317f`](https://github.com/chh-ay/sheetwrite/commit/1a6317f33323cc1c68b22fed35b24d237b6bc278) Thanks [@chh-ay](https://github.com/chh-ay)! - Validating the workbook an XLSX import built measures its JSON size faster: the walk keeps no path until it finds an issue, and it scans each field name once instead of once per cell. On a workbook of a million cells the measurement takes a third less time (158 to 107 ms in Bun, 233 to 142 ms in Node). The checks, the limit and the errors are the same.
  
  A value that is one number, one boolean, `[]` or `{}` and longer than the byte limit is now refused like every other value over the limit; the size check let it pass.

- [#1605](https://github.com/chh-ay/sheetwrite/pull/1605) [`7fa7bbd`](https://github.com/chh-ay/sheetwrite/commit/7fa7bbd724bb32c5120c8bdc5febcb58660d230d) Thanks [@chh-ay](https://github.com/chh-ay)! - The dialog shell (the modal frame, its header and the fields every dialog shares) loads in one chunk of its own in every bundler. Each dialog now gets it from the grid instead of importing it. Webpack no longer copies the shell into each dialog's chunk, so the shell's own code could shrink. The remaining conditional formatting, slicer, timeline, PivotChart, pivot panel and pivot dialog elements are built with the same small helper as the rest of the UI. Nothing changes in what they show or how they behave.

- [#1589](https://github.com/chh-ay/sheetwrite/pull/1589) [`883cb7c`](https://github.com/chh-ay/sheetwrite/commit/883cb7c7789db629788fd8063d5aab00334d23be) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid's menus, dialogs, panels, ribbon, sheet tabs and notes build their elements through one small internal helper instead of repeating `createElement` and attribute calls, so the core bundle is smaller. Nothing changes in what they show or how they behave.

- [#1821](https://github.com/chh-ay/sheetwrite/pull/1821) [`e41cb89`](https://github.com/chh-ay/sheetwrite/commit/e41cb895a7f405777f52cde855a0f9c2743b354a) Thanks [@chh-ay](https://github.com/chh-ay)! - File > Open loads a large workbook faster. The XLSX reader validates the snapshot it builds, and the store that loaded it then validated every cell a second time. The grid's own File > Open now hands the store the reader's check, so the store repeats only the limits of its own options. A snapshot your code passes to `createGridFromSnapshot`, `grid.importWorkbook` or `SheetwriteStore.fromSnapshot` is validated in full, as before, and so is one read with `fromXlsxWorkbook`.

- [#1590](https://github.com/chh-ay/sheetwrite/pull/1590) [`04bd656`](https://github.com/chh-ay/sheetwrite/commit/04bd656d2ffa18f9ddc848e5cd2fcc32efbc3b8c) Thanks [@chh-ay](https://github.com/chh-ay)! - The context menu, ribbon menus and lists, sheet tab menu, panel menus, AutoFilter menus, dropdowns, dialog lists and tabs, and the cell entry lists now share one menu row and one keyboard model, so they move the same way with arrows, Home, End and Page keys. An arrow pressed while no item of a menu has focus now goes to its last item, as other menus already did.

- [#1615](https://github.com/chh-ay/sheetwrite/pull/1615) [`8aa6e8e`](https://github.com/chh-ay/sheetwrite/commit/8aa6e8eacfe8f48f16e6ed7193f0c0851cc8e1b2) Thanks [@chh-ay](https://github.com/chh-ay)! - A transaction no longer gets slower as a workbook gains sheets: the store looks sheets up by ID instead of searching the sheet list.

- [#1614](https://github.com/chh-ay/sheetwrite/pull/1614) [`5d435ce`](https://github.com/chh-ay/sheetwrite/commit/5d435ce873f34534023d970b57580b1ccae4bf34) Thanks [@chh-ay](https://github.com/chh-ay)! - `exportSnapshot()`, and so every grid export, reads each distinct text from the engine once and decodes a sheet's formulas in one pass: on a 50,000-row sheet with 100,000 formulas the snapshot takes about 30% less time. The snapshot is unchanged.

- [#1622](https://github.com/chh-ay/sheetwrite/pull/1622) [`0e58721`](https://github.com/chh-ay/sheetwrite/commit/0e5872105bb2dde3d42235b1a11d2fd015064b05) Thanks [@chh-ay](https://github.com/chh-ay)! - The sync coordinator keeps one entry per queued change instead of five lookups by mutation ID. Sync behaves as before.

- [#1581](https://github.com/chh-ay/sheetwrite/pull/1581) [`cde12e9`](https://github.com/chh-ay/sheetwrite/commit/cde12e937e64443d71500b5b0bfdd5d4f5baf9fd) Thanks [@chh-ay](https://github.com/chh-ay)! - Validation of document snapshots, operations, data models, saved queries, dashboards and external links shares one schema. Validation messages, issue codes and error `messageId`s are unchanged.

- [#1449](https://github.com/chh-ay/sheetwrite/pull/1449) [`484fd8b`](https://github.com/chh-ay/sheetwrite/commit/484fd8bdbf1cdb2b2b17384c172f2ae0070c3a66) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Insert › Tables › Table and `grid.actions.createTable()`: Excel's Create Table dialog over the current region, with "My table has headers", which makes the range a workbook table (Table1, Table2…) with Excel's default style as one undoable step and refuses a range that overlaps another table. Ctrl+L and Ctrl+T (Ctrl+T and ⌘T on a Mac) open it; the Keyboard shortcuts panel strikes through the keys the browser keeps, such as Ctrl+T in Chrome, Edge and Firefox and Ctrl+L in WebKit browsers, with the reason.

- [#1908](https://github.com/chh-ay/sheetwrite/pull/1908) [`e4b0323`](https://github.com/chh-ay/sheetwrite/commit/e4b032312d9499d7ba7e55afeb87bf1f09f43d43) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid inside a `[data-theme="dark"]` or `.dark` ancestor now paints its cells, headers and grid lines in the stylesheet's dark colors from the start. Before, the grid read its CSS theme before its host had the `sheetwrite` class, so the dark variant's custom properties, which the stylesheet sets on `.sheetwrite`, did not reach the canvas; only a host that already had the class, or a later `replaceTheme(undefined)`, got them.

- [#1921](https://github.com/chh-ay/sheetwrite/pull/1921) [`8d8627b`](https://github.com/chh-ay/sheetwrite/commit/8d8627b8b00b3d75445a9a3e3265af57c66db526) Thanks [@chh-ay](https://github.com/chh-ay)! - In the dark theme a chart's first and fourth series no longer share nearly the same light blue, nor its third and sixth the same green. The dark defaults for accents 1 and 3 are now Excel's Lighter 20% tints (`#44809b`, `[#478950](https://github.com/chh-ay/sheetwrite/issues/478950)`) instead of Lighter 40%, so the first six series stay as far apart as in the light theme and each keeps 3:1 against the chart's surface.

- [#1613](https://github.com/chh-ay/sheetwrite/pull/1613) [`d085569`](https://github.com/chh-ay/sheetwrite/commit/d085569094e0919ce3f00038f04f346f5741c0d6) Thanks [@chh-ay](https://github.com/chh-ay)! - A dashboard narrower than 40rem, as on a phone, stacks its items in one column at the view's width, each as tall as its box, instead of squeezing twelve columns or scrolling sideways. Items are in the document in reading order (top to bottom, then left to right), so the stacked order and a screen reader's match the wide grid. The resize handle hides while the items are stacked.

- [#1769](https://github.com/chh-ay/sheetwrite/pull/1769) [`3aaca9f`](https://github.com/chh-ay/sheetwrite/commit/3aaca9f4e89c432670c17dd9a79c475e0669421a) Thanks [@chh-ay](https://github.com/chh-ay)! - The stylesheets no longer carry three rules for classes that no element has: `.sheetwrite-format-cells-narrow`, `.sheetwrite-panel-row` and `.sheetwrite-scrim`.

- [#1492](https://github.com/chh-ay/sheetwrite/pull/1492) [`2dacda5`](https://github.com/chh-ay/sheetwrite/commit/2dacda5b6ff07607b5d95fb65b688c9a3175506b) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal cleanup with no behaviour change: `SheetwriteErrorCode` and `SheetwriteErrorOperation` are now derived from `SHEETWRITE_ERROR_CODES` and `SHEETWRITE_ERROR_OPERATIONS`, and formula-assist reads column letters with core's `labelToCol`.

- [#1974](https://github.com/chh-ay/sheetwrite/pull/1974) [`3165da7`](https://github.com/chh-ay/sheetwrite/commit/3165da7ea2ba93babc2c685161014b659ee8b905) Thanks [@chh-ay](https://github.com/chh-ay)! - The list in a warning, such as the values a merge discards or what an XLSX export cannot save, takes a Tab stop only while it scrolls. In Firefox, Tab from the warning's Close button stopped on a short list that did not scroll before it reached the buttons. A list long enough to scroll stays reachable by Tab in every browser, Safari included, so the keyboard can scroll it.

- [#1532](https://github.com/chh-ay/sheetwrite/pull/1532) [`9a9dd99`](https://github.com/chh-ay/sheetwrite/commit/9a9dd99431858163eaae68aeeb5f4e9c9a8edcf8) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's full alignment options. `CellStyle.align` adds Fill (`"fill"`, the text repeats across the cell), Justify (`"justify"`), Center Across Selection (`"centerAcrossSelection"`, centered over the empty cells to its right that share it, without a merge) and Distributed (`"distributed"`); `verticalAlign` adds `"justify"` and `"distributed"`; `indent` now also moves distributed text in from both edges. New `CellStyle.shrinkToFit` draws text wider than its cell in a smaller font, and `CellStyle.textRotation` turns text by an angle from -90 to 90 degrees or stacks its letters (`"vertical"`). The grid paints each of them, row and column auto-fit make room for turned text, and XLSX import and export keep them as `<alignment horizontal vertical indent shrinkToFit textRotation>`.
  
  Format Cells › Alignment has Excel's layout: the full Horizontal and Vertical lists, Indent, Wrap text and Shrink to fit, and Orientation with Vertical Text, a dial and Degrees. Home › Alignment adds Decrease Indent, Increase Indent and the Orientation menu (Angle Counterclockwise, Angle Clockwise, Vertical Text, Rotate Text Up, Rotate Text Down, Format Cell Alignment), each with its own glyph. New `grid.actions.stepIndent(direction)` and `grid.actions.setTextRotation(rotation)`, and `grid.actions.formatCells({ tab })` opens the dialog on a tab.

- [#1691](https://github.com/chh-ay/sheetwrite/pull/1691) [`25a2037`](https://github.com/chh-ay/sheetwrite/commit/25a2037978e72d6b3e09e55aa86c68c2880238bf) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting, AutoFill, Paste Special and Center Across Selection follow Excel:
  
  - A sort puts space and punctuation before text digits, then letters, as Excel's Data › Sort does (Microsoft's sort order table lists the digits first).
  - AutoFill counts up a whole number and a space at the start of text: `1 Apple` fills `2 Apple`, `3 Apple`…, before any number at the end, and without the zero padding of `01 Apple`.
  - Paste Special with Divide gives the error value `#DIV/0!` when a number is divided by a copied 0, not the formula `=1/0`.
  - Center Across Selection stops at a cell that holds empty text: a title centres in its own cell when the next cell holds `""`.

- [#1722](https://github.com/chh-ay/sheetwrite/pull/1722) [`3833e0f`](https://github.com/chh-ay/sheetwrite/commit/3833e0f6e4fa3b33dad956a3c8f36c4a6720576e) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes a workbook's data model as Excel's own, so Excel for Windows opens the file with its relationships in Manage Relationships and its measures in the data model, calculated by Excel. Export writes the `xl/model/item.data` part ([MS-XLDM]) with the tables that relationships, measures and model pivots use, a connection per model table, their hidden `_xlcn.` names and the `x15:dataModel` declaration. Measures are written as their DAX text. The writer is TypeScript and loads only for workbooks with a data model. When Excel could not load the model (a measure DAX cannot express, a key column with blanks or repeated values, a cell error, a name a file cannot hold, or other data connections), export keeps it in Sheetwrite metadata only, as before, and says why. Model pivots are still written as the cells of their current output. Import no longer reports the data model part as dropped. `@sheetwrite/core/codec` exports `numberFormatDateKind`.

- [#1693](https://github.com/chh-ay/sheetwrite/pull/1693) [`98eb418`](https://github.com/chh-ay/sheetwrite/commit/98eb418bfdb994674dc603c1156cc2d2d1499342) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional formats and cell drawing follow Excel:
  
  - Picking a data bar from **Conditional Formatting › Data Bars** over cells that already have a data bar over exactly those cells replaces it, so Solid Fill after Gradient Fill leaves one data bar.
  - **Clear Rules from Selected Cells** orders the remaining areas as Excel does: the rules over the same cells as a data bar or colour scale list a first area of one cell last, so A1:A8 without A2 applies to `A3:A8,A1`.
  - An accounting underline under a number spans only the number; under text it still spans the cell.
  - Below 40% zoom the grid draws no cell gridlines; the header separators stay.
  - On a right-to-left sheet, a number with General alignment sits at the right of its cell, as text without letters sits at the left.

- [#1455](https://github.com/chh-ay/sheetwrite/pull/1455) [`461312d`](https://github.com/chh-ay/sheetwrite/commit/461312d52a7ad1db74179043a12c76e9ea65f97a) Thanks [@chh-ay](https://github.com/chh-ay)! - Defined names follow Excel's rule: a name is refused only when it is a cell reference within Excel's sheet (`A1` to `XFD1048576`, or an R1C1 reference such as `R1C1`, `R` or `C`), so `Sales2026` and `XFE1` are valid names and `XFD1` is not. A name may also start with `\` and hold `.`. The name box and Name Manager define only names Excel accepts, of at most 255 characters; a document saved by an earlier version keeps the names it has, such as `R`. The name box takes R1C1 references, goes to a row past a spreadsheet's last row by adding the rows it needs, as Excel's sheet always has 1,048,576 rows, and gives the grid the keys after Enter also when it is mounted outside the spreadsheet shell; so does the formula bar.

- [#1692](https://github.com/chh-ay/sheetwrite/pull/1692) [`2671617`](https://github.com/chh-ay/sheetwrite/commit/26716179efbcc15fc26434dd55493583f84e3e7c) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables group dates and show Difference From as Excel does:
  
  - A date field that the PivotTable Fields list puts on Rows or Columns gets Excel's automatic date grouping. Dates in two or more years group by Years, Quarters and Months, dates in two or more months of one year (a whole year included) by Months and Days, and dates in one month stay daily. Each part is its own grouped field (`Months (Date)`) above the date field, with its items collapsed, so the PivotTable first shows `Jan`, `Feb`, `Mar`. The groups keep Auto bounds, so a refresh keeps them over the new dates. `getPivotFields` reports the same parts in `automaticDateGroups`.
  - Difference From counts a missing value as 0 on either side: a region without Q2 sales, after one with 20, shows `-20`, not `#NULL!`. A base item that lacks the cell's inner item still gives a blank cell, and % Of and % Difference From keep `#NULL!` for a cell without values.

- [#1696](https://github.com/chh-ay/sheetwrite/pull/1696) [`983c577`](https://github.com/chh-ay/sheetwrite/commit/983c577ece59650dd0f1a6138a8ed19ab919c945) Thanks [@chh-ay](https://github.com/chh-ay)! - Ribbon, split panes, table filters, fills and chart presets follow Excel:
  
  - KeyTips: Decrease Indent is 5 and Increase Indent 6, Insert › Link is I2, and the collapsed Clipboard and Cells groups are ZL and ZC.
  - The Sort dialog's message for a column sorted twice reads as Excel's: "Qty is being sorted by values more than once.  Delete the duplicate sort criteria and try again."
  - Split panes: the wheel scrolls the active pane wherever the pointer is; View › Split over frozen panes only unfreezes them; a zoom moves the bars with the cells, so the top and left panes keep their rows and columns.
  - Tables: Table Design › Filter Button off hides the buttons and keeps the filter (saved as Excel's `hiddenButton`); Create Table over a filtered range keeps the filter as the table's own; Data › Filter is greyed out and does nothing over a table and cells beside it; Data › Filter in a table without a header row brings the header row back with its buttons.
  - Fill: Fill Without Formatting copies the source's data validation with the values, and Fill Formatting Only keeps the cells' own rules.
  - Chart Design: Quick Layout and Chart Styles set what Excel's do for each kind, with 10 layouts for bar charts and 8 for area charts.

- [#1797](https://github.com/chh-ay/sheetwrite/pull/1797) [`0ab295c`](https://github.com/chh-ay/sheetwrite/commit/0ab295c405b5926bbcbdaa0209d23e80df5b294b) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's Export XLSX button says that it saves the active sheet's values as a table.

- [#1450](https://github.com/chh-ay/sheetwrite/pull/1450) [`663f168`](https://github.com/chh-ay/sheetwrite/commit/663f1684f053f51daf6996300ed08c12495fc8dd) Thanks [@chh-ay](https://github.com/chh-ay)! - While the fill handle drags, the cells keep showing their own values, as in Excel: the dashed outline shows the cells the fill will cover and the tip shows the value the last one will get. Before, each new cell's value was drawn faintly over the value already in it, so neither could be read. On a touch screen the fill handle is a round grip twice the size, a finger within 22 px of it grabs it, and dragging it fills instead of panning the sheet; before, the browser took the drag as a pan and cancelled the fill. A tap near the grip that drags no fill selects the tapped cell.

- [#1564](https://github.com/chh-ay/sheetwrite/pull/1564) [`979c479`](https://github.com/chh-ay/sheetwrite/commit/979c4798130bbdde2b5e2845c869ec91abfbc226) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone, the AutoFilter dropdown (a worksheet's, a table's or a PivotTable field's) fills the screen, as a large dialog does there, so its value list shows every value that fits and scrolls the rest, with OK and Cancel at the bottom. Before, it opened beside the header row and its list could shrink to two rows.

- [#1946](https://github.com/chh-ay/sheetwrite/pull/1946) [`71a92e5`](https://github.com/chh-ay/sheetwrite/commit/71a92e503a6445210eaf5628acde51fe167781b4) Thanks [@chh-ay](https://github.com/chh-ay)! - Find as you type stays fast on sheets with number formats. The engine compares a number in a number format by the text it shows (Look in: Values) or by the formula bar's text (Look in: Formulas), in its column's locale. It writes those texts while the find bar is open, formatted columns first and in steps that fit a frame, so JavaScript no longer keeps a copy of them. A search that needs a formatted column before its texts are written writes them once, and later keystrokes read them. A query holding a character a column's format can't show skips that column. The formatter loads with the engine's text family on the first search. Until that family arrives, a search reads the sheet in JavaScript, which follows the same rules.

- [#1887](https://github.com/chh-ay/sheetwrite/pull/1887) [`24e62e2`](https://github.com/chh-ay/sheetwrite/commit/24e62e29ee7a4a048a005c57157655735c593b33) Thanks [@chh-ay](https://github.com/chh-ay)! - Find as you type stays fast on large sheets. When the find bar opens, the grid writes the texts that searches compare, a chunk at a time between frames: the engine's text of every number, and the text of each number in a number format. The grid writes them again after an edit or a format change, or after a switch to another sheet, and frees them when the bar closes. A search that only adds characters to the last query rereads only the last matches. A number column's format rules out queries that hold a character the format can't show. A search result's `matches` are built only when first read, so the find bar's count of a million matches costs nothing extra.

- [#1550](https://github.com/chh-ay/sheetwrite/pull/1550) [`9ff8246`](https://github.com/chh-ay/sheetwrite/commit/9ff824638f6bf47e086dbc088bf95a1f62648842) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells offers Excel's Underline styles (Double, Single Accounting, Double Accounting) on the Font tab, the two diagonal border buttons on the Border tab, and Pattern Color, Pattern Style and Fill Effects… on the Fill tab. Fill Effects makes Excel's two-color gradients by shading style and variant. The `borderDiagonalUp` and `borderDiagonalDown` glyphs join the icon sheet.

- [#1946](https://github.com/chh-ay/sheetwrite/pull/1946) [`71a92e5`](https://github.com/chh-ay/sheetwrite/commit/71a92e503a6445210eaf5628acde51fe167781b4) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar and the cell editor write a date with a time as Excel's formula bar does, with two spaces between them (`1/15/2026  9:30:00 AM`), and open a date Excel cannot show, one before 1900 or past 9999 whose cell fills with `#`, as its stored number (`-1`). Find, Look in: Formulas, compares those same texts, as Excel's Find does: such a date matches `-1`, never `#`.

- [#1464](https://github.com/chh-ay/sheetwrite/pull/1464) [`7c81e12`](https://github.com/chh-ay/sheetwrite/commit/7c81e123a976101afa81bcf7f7d4ca8d2c8040a9) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar and the cell editor show a date, a time or a percentage as Excel's formula bar does in every column but a text one, not only in a `general` column: a date in the short date (`1/5/2025`), a date with a time as `1/5/2025 9:30:00 AM`, and a percentage as `15%`. Before, a `number` or `currency` cell in a date or percent format showed its stored number (`45662`, `0.15`), and a `date` column showed `2025-01-05`. Typing the shown text back in a `number`, `currency` or `date` column reads the same value.

- [#1524](https://github.com/chh-ay/sheetwrite/pull/1524) [`91eed47`](https://github.com/chh-ay/sheetwrite/commit/91eed47755a5ba1cef6778a5ff9f2834f59c6af5) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula AutoComplete lists the functions real workbooks call most first. With every function in the engine, a rare function often came first and took Tab: `=S` then Tab gave `SEC(`. The list now puts the name typed in full first, then functions by how often the formulas of a sample of real workbooks call them, then longer names, then A to Z, so `=S` then Tab gives `SUM(`. `analyzeFormula` returns `completion.matches` in that order.

- [#1658](https://github.com/chh-ay/sheetwrite/pull/1658) [`a4e9e8c`](https://github.com/chh-ay/sheetwrite/commit/a4e9e8c22628c3f9c551012d7a3363429c9f92a3) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar refuses more of the formulas Excel refuses when they are entered: a value where ISFORMULA, FORMULATEXT, RANK, RANK.EQ, RANK.AVG or a database function (DSUM and the other D functions) takes a reference, a LAMBDA parameter that is not a name, and a value in a union such as `=SUM((A1,1))`. It now accepts INDEX's fourth argument, `area_num`, which picks one area of a union reference.

- [#1487](https://github.com/chh-ay/sheetwrite/pull/1487) [`9e76ce9`](https://github.com/chh-ay/sheetwrite/commit/9e76ce90488891bc35e8523369e60d9da2b0c376) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula help's result preview no longer reads a sheet that is gone. When the host deleted the edited cell's sheet, or disposed the store, while typing paused, the pending preview threw `Sheetwrite: unknown sheet` from a timer. It now shows no preview for that cell.

- [#1634](https://github.com/chh-ay/sheetwrite/pull/1634) [`db562bf`](https://github.com/chh-ay/sheetwrite/commit/db562bf0d3052eddab68f1d970faaa9a85164c8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Fraction formats show what Microsoft 365 Excel shows, in TEXT and in cells:
  
  - A negative number that rounds to zero keeps its sign when the code shows a whole number: `-0.0001` as `# ?/?` is `-0    `, not `0    `.
  - When the fraction rounds away with a fixed denominator, the blanks are as wide as the denominator: `2` as `# ?/2` is `2` and four spaces, and as `# ??/100` it is `2` and seven spaces.
  
  TEXT returns `#VALUE!` when its result would be longer than 255 characters, as Excel does: `=TEXT(1E+255,"0")`, `=TEXT(REPT("a",256),"@")`, and a percent code that takes the number past the largest number, such as `=TEXT(9.99999999999999E+307,"0%")`, which returned `#NUM!` before.

- [#1516](https://github.com/chh-ay/sheetwrite/pull/1516) [`80a56f1`](https://github.com/chh-ay/sheetwrite/commit/80a56f1d541e14750551f5e15086760cea82aed2) Thanks [@chh-ay](https://github.com/chh-ay)! - Dates and other numbers paint right-aligned under General alignment whatever the column type, as in Excel; a `type: "date"` column painted them at the left.

- [#1973](https://github.com/chh-ay/sheetwrite/pull/1973) [`10fc274`](https://github.com/chh-ay/sheetwrite/commit/10fc274d2d1f519ebfb2d4799e64218b3a26d2a5) Thanks [@chh-ay](https://github.com/chh-ay)! - In a German (de-DE) column, the formula bar shows a date with its time, 00:00:00, as Excel does (`15.01.2026  00:00:00`). The cell editor and Find, Look in: Formulas, follow it.

- [#1742](https://github.com/chh-ay/sheetwrite/pull/1742) [`eecb835`](https://github.com/chh-ay/sheetwrite/commit/eecb835eb2a7e04b6c84c7c2a471886d2481289a) Thanks [@chh-ay](https://github.com/chh-ay)! - The chrome builds every element through one typed DOM helper, so the menus, dialogs, panels and ribbon render exactly as before while a mistyped property, event or style can no longer ship.

- [#1729](https://github.com/chh-ay/sheetwrite/pull/1729) [`22dd2d5`](https://github.com/chh-ay/sheetwrite/commit/22dd2d5f50aa69cc7536851558d650a1107055a5) Thanks [@chh-ay](https://github.com/chh-ay)! - The Highlight Cells Rules dialogs open with Excel's values. Equal To opens on the midpoint of the selection's lowest and highest numbers, as Greater Than and Less Than do, and opens empty when the selection holds no number. Text that Contains opens on the active cell's text.

- [#1505](https://github.com/chh-ay/sheetwrite/pull/1505) [`3ef80b8`](https://github.com/chh-ay/sheetwrite/commit/3ef80b8e7ba73c26ff15ace9468b8b3ed5faa405) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history keeps every workbook field. A checkpoint of a workbook with a data model, saved queries or linked workbooks could not be read back, so its versions failed to open or restore; a checkpoint now writes and reads the fields of one list that the snapshot type keeps complete. Restoring a workbook version also brings back its saved queries, and an undo puts back the current ones.

- [#1473](https://github.com/chh-ay/sheetwrite/pull/1473) [`9d53505`](https://github.com/chh-ay/sheetwrite/commit/9d53505171b059fae71bc18d20f3e192e1e50434) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas accept Excel's implicit intersection operator `@`, which was a syntax error before: `=@A1:A10` returns the cell in the formula's row, and `=@SEQUENCE(3)` returns the top-left value, as in Excel. XLSX import reads a formula that the file does not mark as a dynamic array the way Excel does, with implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns one value instead of spilling, `=SUM(A1:A3*B1:B3)` as `=SUM(@A1:A3*@B1:B3)`, and Excel's `_xlfn.SINGLE(A1:A10)` reads as `@A1:A10` instead of `#NAME?`. A workbook that an earlier Sheetwrite saved with such a formula opens with `@` where Excel shows it. A legacy array formula (Ctrl+Shift+Enter) imports as a formula that spills from its first cell instead of inert text, and a data table keeps the values Excel saved, its first cell's included. Export writes a formula that reads a range as an array where Excel would intersect it, such as `=SUM(A1:A3*B1:B3)`, as a dynamic array, so Excel computes the same result; it leaves out an `@` that Excel shows anyway and writes any other as `_xlfn.SINGLE`. Export also writes `AVG` and `POW` as `AVERAGE` and `POWER`, which Excel showed as `#NAME?`. `formulasFromXlsx` takes a `legacy` flag for formulas without dynamic-array metadata, `convertXlsxFormulas` takes the same flag after `exporting`, and `XlsxFormulaEngine.convert` takes the direction `"import-legacy"`.

- [#1453](https://github.com/chh-ay/sheetwrite/pull/1453) [`63cad14`](https://github.com/chh-ay/sheetwrite/commit/63cad14c69725ae9893e9d356e21766ce3cbe37b) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook with Excel slicers or timelines imports and opens again. Excel writes a defined name that holds `#N/A` for each slicer and timeline, such as `Slicer_Region`, and the engine refused it, so the whole workbook failed to load with `invalid named range`. Formulas and defined names now accept error constants such as `#N/A` and `#DIV/0!`, and the `Sheet1!#REF!` that Excel writes for a reference whose cells were deleted, as Excel does: `=#N/A` returns `#N/A` where it returned `#VALUE!` before, and a formula that uses such a name returns the error. XLSX import drops a defined name that a store would still refuse, such as `=Sheet1!Name`, with an `unsupported-feature` warning whose new `name` field names it and whose message gives the reason, and imports the rest of the workbook. `SheetwriteStore.fromSnapshot` still refuses a snapshot with such a name.

- [#1480](https://github.com/chh-ay/sheetwrite/pull/1480) [`f584722`](https://github.com/chh-ay/sheetwrite/commit/f584722218e2b86c6180cc2b3424981ebd60bdd1) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel slicers, timelines and query tables survive a Sheetwrite round trip, so Excel opens them working again. XLSX import keeps each slicer and timeline cache, slicers and timelines part and drawing shape as kept parts where it dropped them before, and export lists them again in the `extLst` of `workbook.xml` and of their sheet, with the table, column and sheet numbers of the saved file. A slicer or timeline is kept while the table column it lists, or each kept PivotTable it filters, is kept; otherwise it is dropped with an `unsupported-feature` warning that names it, and its shape leaves the drawing. A slicer over a PivotTable that Sheetwrite reads as a pivot definition is still dropped, because export writes that PivotTable anew. Sheetwrite does not show Excel slicers or apply their filters.
  
  A table that a data connection fills keeps its `queryTable` part: export writes the table as a query table again, with its fields renumbered to the table's columns, so Excel can refresh it from the kept connections. Before, only a Power Query codec wrote a query table. `XlsxSourceGraph` has a new `links` field: the tables, columns and sheets that a kept part names by Excel's numbers.

- [#1818](https://github.com/chh-ay/sheetwrite/pull/1818) [`9afba6f`](https://github.com/chh-ay/sheetwrite/commit/9afba6f19914070b109b0c8633c41bf7f69aa684) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel file with a large part that the workbook keeps as it is, such as a data model of a few hundred thousand rows, imports again. The snapshot check of a kept part's base64 failed once the part passed about 7.5 MB: in Bun the workbook was rejected as invalid, and in Node the check threw "Maximum call stack size exceeded". It now checks each character in one pass and accepts exactly what it accepted before.

- [#1519](https://github.com/chh-ay/sheetwrite/pull/1519) [`ec45399`](https://github.com/chh-ay/sheetwrite/commit/ec4539949dd582c2439734af0030cc5a7015fe78) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid's first load is smaller: the context menu, the sheet tabs, the note popover, the list dropdown, the custom-editor host and the chart layer now load on first use, with no API change. The grid preloads them once its first frame has painted and the page is idle, or as soon as a pointer or focus reaches it, so a first right-click or tab switch shows no delay. A right-click that comes before the menu's code arrives opens the menu when it does. The tab bar keeps its height while its tabs load, and a workbook with several sheets, or `tabs: true`, loads its tabs at once.

- [#1545](https://github.com/chh-ay/sheetwrite/pull/1545) [`37e02aa`](https://github.com/chh-ay/sheetwrite/commit/37e02aae94c09aa91ac1e62e528fb01e72a7904f) Thanks [@chh-ay](https://github.com/chh-ay)! - Sheet tabs are in the grid's first frame again. `initSheetwrite` starts loading their code alongside the engine, which takes far longer, so the tabs are ready when the grid paints. If their code is still loading, a grid with several sheets or `tabs: true` holds its first frame until they arrive, so its cells never show without their tabs; a single sheet's tabs then follow at idle. The spreadsheet shell's tabs now load the same way and always show, as in Excel, which takes about 7 KB brotli off the shell's first load.

- [#1495](https://github.com/chh-ay/sheetwrite/pull/1495) [`e9d8dc2`](https://github.com/chh-ay/sheetwrite/commit/e9d8dc27495a25e0d4d4cf0591c13100b650276d) Thanks [@chh-ay](https://github.com/chh-ay)! - Lookups, N and T, and formula entry follow Excel more closely:
  
  - The approximate search of MATCH (1 and -1), VLOOKUP and HLOOKUP with TRUE, and LOOKUP halves over the values of the lookup value's type only, as Excel's does. The text `"2"` no longer matches a number, `=LOOKUP(2,1/(A1:A9="x"),B1:B9)` skips the errors and finds the last match, a mixed list finds the last number or text of the key's type, and among equal values the last one is answered (`=MATCH(1,{1,1,1},1)` is 3, where it was 1). An unsorted list gives where the halving ends, as in Excel, where it gave `#N/A`.
  - N and T of a range read its top-left cell (`=SUM(N(A1:A3))` is A1's number), where they gave `#VALUE!`.
  - SEQUENCE and HYPERLINK run once for each cell of a range; each SEQUENCE element keeps the top-left value of its own sequence, as Excel gives 1 for `=SEQUENCE(5,,{1})`.
  - Enter refuses what Excel refuses, with "There's a problem with this formula": a call of a known function with the wrong number of arguments (`=PI(1)`, `=AND()`) and a value where an argument must be a reference (`=COUNTIF(1/0,">1")`, `=ROW(1)`, `=OFFSET(1,0,0)`). Formula help marks the second kind too. Files and API calls that hold such formulas still load; the cell shows `#VALUE!`, which COUNTBLANK of a value now gives as well.

- [#1825](https://github.com/chh-ay/sheetwrite/pull/1825) [`9eba61c`](https://github.com/chh-ay/sheetwrite/commit/9eba61c87b7465f5c37d3857d1773508b8e571fd) Thanks [@chh-ay](https://github.com/chh-ay)! - In the cell context menu, "Paste Options:" now starts in the same column as the menu's icons and its paste buttons. A PivotTable's row label dropdown does the same with its "Select field:" caption, and its field box now reaches the menu's right edge.

- [#1928](https://github.com/chh-ay/sheetwrite/pull/1928) [`1564ffc`](https://github.com/chh-ay/sheetwrite/commit/1564ffcc71dbd82a22c407bd5bb3756a03adcaba) Thanks [@chh-ay](https://github.com/chh-ay)! - A context menu opened with the mouse or a finger no longer shows its first command as chosen; the focus ring appears once a key moves to a command, and the Menu key or Shift+F10 still opens the menu on its first command. A context menu keeps 8 px clear of the window's edges, as other popups do. On a touch screen, a picture's menu opens as the action bar beside the picture, as a cell's menu does.

- [#1828](https://github.com/chh-ay/sheetwrite/pull/1828) [`c5d66ff`](https://github.com/chh-ay/sheetwrite/commit/c5d66ff81f5b219b5fac48526ec9142f12475d05) Thanks [@chh-ay](https://github.com/chh-ay)! - A filter on a model pivot's field from a stored table or a calculated column now lists the field's items: the pivot's Row and Column Labels dropdowns, PivotTable Fields and Keep Only Selected Items read them from the engine (`pivotQuery` answers a model field's distinct values), as they read a worksheet table's column. The dropdown and the field list name such a field by its column name.

- [#1870](https://github.com/chh-ay/sheetwrite/pull/1870) [`3ebf4fc`](https://github.com/chh-ay/sheetwrite/commit/3ebf4fc6155fb28d9cde9de4b513ebc9dc3ca6c4) Thanks [@chh-ay](https://github.com/chh-ay)! - Muted text keeps 4.5:1 contrast on the fills it sits on:
  
  - a menu's shortcut hint on the row under the pointer or the keyboard;
  - the Name Manager's labels and note on the selected name's tint;
  - a struck-through shortcut the browser keeps (⌘H on a Mac);
  - Format Cells' border preview text;
  - danger text, such as the macOS ⌘H warning, in the dark theme.

- [#1929](https://github.com/chh-ay/sheetwrite/pull/1929) [`be68fd0`](https://github.com/chh-ay/sheetwrite/commit/be68fd017ec992d061d9aa544b496b68c1ddf3e2) Thanks [@chh-ay](https://github.com/chh-ay)! - When several defined names refer to exactly the selected range, the name box shows the first from A to Z, as Excel's does. It showed a name scoped to the sheet before a workbook name, and otherwise the name defined first.

- [#1886](https://github.com/chh-ay/sheetwrite/pull/1886) [`6ff1cbf`](https://github.com/chh-ay/sheetwrite/commit/6ff1cbf983692c6920591798dee33b1b40b27511) Thanks [@chh-ay](https://github.com/chh-ay)! - Name Manager lists names A to Z, as Excel's does. The list followed the order names were defined in, so undoing the removal of a name, or of a sheet that held one, moved that name to the end of the list.

- [#1454](https://github.com/chh-ay/sheetwrite/pull/1454) [`5782fb9`](https://github.com/chh-ay/sheetwrite/commit/5782fb983336bf67bddd5a21f540c49744ac0ab2) Thanks [@chh-ay](https://github.com/chh-ay)! - The note editor opens beside its cell, as in Excel. On a phone, where neither side of the cell has room, it opens under the cell, or over it near the bottom of the screen, inside the screen and never on the cell. Its accessible name is the cell's reference, such as "Note for B2".
  
  The ribbon has a Review tab with Excel's Notes commands: New Note, Previous Note, Next Note, Show/Hide Note and Show All Notes, each with its own glyph. Previous Note and Next Note step through the workbook's notes by rows and sheets and open each note's editor. Show/Hide Note and Show All Notes keep notes on screen beside their cells. Show/Hide Note is also on the context menu of a cell with a note. Hosts run them with `grid.actions.previousNote()`, `nextNote()`, `showHideNote()` and `showAllNotes()`; the command states `showHideNote` and `showAllNotes` report them.

- [#1892](https://github.com/chh-ay/sheetwrite/pull/1892) [`6386969`](https://github.com/chh-ay/sheetwrite/commit/63869698c7ce131d19d579b2c247f22f02359c4d) Thanks [@chh-ay](https://github.com/chh-ay)! - Cells and `TEXT()` format numbers as Excel shows them, checked against texts read off in Excel 16.0 desktop. A negative that rounds to zero has no minus sign (`-0.004` with `0.00` is `0.00`). Scientific codes round on the 15 significant decimal digits (`0.365` with `0.0E+00` is `3.7E-01`), and a code with more than one integer placeholder shows engineering notation (`##0.0E+0` shows `12345` as `12.3E+3`). `_)` leaves a space in a cell as in `TEXT()`, a currency tag writes its symbol in `TEXT()` as in a cell (`[$€-407]`, `[$CHF]`), and commas after the last decimal place scale by thousands (`#,##0.0,,"M"`). A fraction code picks the fraction Excel picks, which is not always the closest one (`3.14159265` with `# ??/??` is `3  1/7 `). A date format shows serial 0 as January 0, 1900 and fractions of a second (`ss.000`) in cells; a negative serial or one past December 31, 9999 fills its cell with `#` and is `#VALUE!` in `TEXT()`, where cells used to show a wrong date or throw past about 100 million.

- [#1903](https://github.com/chh-ay/sheetwrite/pull/1903) [`dd30672`](https://github.com/chh-ay/sheetwrite/commit/dd30672d511886c2e4306aff928314c45dd492b3) Thanks [@chh-ay](https://github.com/chh-ay)! - A column's `numberLocale` shows numbers and dates as Excel shows them in that locale. For en-US, en-GB, de-DE and fr-FR the separators, month and day names, short date and long time are Excel's own, read off in Excel with Windows set to each region, which differ from the browser's `Intl` (fr-FR groups digits with a space and abbreviates January as `janv`; de-DE abbreviates March as `Mrz`); other tags keep `Intl`'s. `/` in a date code writes the locale's date separator (`d/m/yyyy` is `15.1.2026` in de-DE), a fraction of a second its decimal separator, and `mmmmm` the month's first letter. A `[$-407]` tag in a date code shows that locale's names. `A/P` writes `A` or `P` as Excel does, where it wrote `AM` or `PM`. The formula bar shows a time in the locale's long time (`09:30:00` in de-DE, where it showed `9:30:00`) and a percentage with its decimal separator (`12,3%`).

- [#1461](https://github.com/chh-ay/sheetwrite/pull/1461) [`0bbf804`](https://github.com/chh-ay/sheetwrite/commit/0bbf80493dd1c9a6b74044af91b7489766c59c58) Thanks [@chh-ay](https://github.com/chh-ay)! - Every dropdown in Sheetwrite's dialogs, panels and menus (Format Cells, Data Validation, Find and Replace, the AutoFilter conditions, a PivotTable field's Select field and its Label, Value and Top 10 filters, the Chart, PivotTable Fields, Sort, Name Manager, Measures, Relationships, Queries, KPI card and version history panels, and the ribbon's table picker) is now one Sheetwrite dropdown instead of the browser's `<select>`. It looks the same in every browser and theme, shows a check on the chosen option, and opens its list over the page, so a scrolling panel no longer clips it; the list closes when its field scrolls away, as Excel's drop-down lists do. Up and Down, Home and End, Page Up and Page Down, typing an option's first letters, Enter, Escape and Alt+Down work as in Excel's dialogs, and the rows are 44 px tall on a touch screen. `.sheetwrite-select` now styles that dropdown's button, which holds a `.sheetwrite-label` and a `.sheetwrite-chevron`, instead of a box around a native `<select>`.

- [#2022](https://github.com/chh-ay/sheetwrite/pull/2022) [`a5169e3`](https://github.com/chh-ay/sheetwrite/commit/a5169e39bc85a0fb445904ee4df921f74179ffad) Thanks [@chh-ay](https://github.com/chh-ay)! - Scrolling and resizing with a cell selected repaint less. The marks over the cells (the active cell's ring, the selection and the fill handle) now change only the parts that move, so a row or column resize and a scroll with a cell selected cost about what they did in 0.7, before the grid opened with an active cell.

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1568](https://github.com/chh-ay/sheetwrite/pull/1568) [`4032b01`](https://github.com/chh-ay/sheetwrite/commit/4032b018307c651e8d33f75f92cc6f22f67995d2) Thanks [@chh-ay](https://github.com/chh-ay)! - The Page Layout tab has Excel's KeyTip, P, and Sheet Right-to-Left has SR, so Alt, P, S, R turns the sheet right-to-left.

- [#1854](https://github.com/chh-ay/sheetwrite/pull/1854) [`ae3ef34`](https://github.com/chh-ay/sheetwrite/commit/ae3ef34f8e4f30389786eb4e37bb39dcea531eae) Thanks [@chh-ay](https://github.com/chh-ay)! - A side panel's OK and Cancel stay at the panel's foot, on a band across the panel, while a long form such as Insert Slicers scrolls under them; a short form keeps them right under its last field. A dialog's tab strip that is cut by its edge, as PivotTable Options' is on a phone, fades the cut end, so the hidden tabs show that more follows. A list row's pick button, as the Name Manager's, now lies beside the row's own buttons rather than under them, and on a phone it fills the whole 44 px row.

- [#1944](https://github.com/chh-ay/sheetwrite/pull/1944) [`230b736`](https://github.com/chh-ay/sheetwrite/commit/230b7362cae34d09460bcd64ef85489892980e22) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone, the sheet tabs get the bottom row while the status has nothing to say: a status that would only read Ready takes no room until Enter, Edit, Point, totals or progress have something to show, and keeps only a small space at its sides. The scroll arrows show only while the tabs overflow, the active tab stays whole between them, and no part of an inactive tab shows beside either arrow.

- [#1630](https://github.com/chh-ay/sheetwrite/pull/1630) [`999b8d9`](https://github.com/chh-ay/sheetwrite/commit/999b8d9459608199659748617c6d59bf95b351cb) Thanks [@chh-ay](https://github.com/chh-ay)! - The last controls under a touch target from the 0.8.0 sweep reach 44 px on a touch screen:
  - a check, radio or switch with no label around it, such as the Rules Manager's Stop If True;
  - a timeline's Time Level, which WebKit drew 18 px tall. It now draws as accent text with a chevron in every browser, as Excel's does;
  - a selected chart's Chart Elements button;
  - New Formatting Rule's colour boxes, now as tall as the lists beside them;
  - a filter dialog's OK.

- [#1606](https://github.com/chh-ay/sheetwrite/pull/1606) [`7fc2885`](https://github.com/chh-ay/sheetwrite/commit/7fc2885a77eae08c99423850b1224b9a46783716) Thanks [@chh-ay](https://github.com/chh-ay)! - Touch screens get whole 44 px targets in the last places that were smaller: a name box or formula bar mounted outside the shell, a slicer's values, and a folded ribbon group with a short label such as Undo. A slicer's values and a phone's colour swatches paint a 36 px box and reach the rest of the target, as a dialog's buttons do. On a phone a Format Cells colour picker opens whole in view, with Standard Colors and More Colors…, so it no longer needs a scroll. The Fill tab's Sample reaches down to the buttons, and the Keyboard shortcuts column headers that only screen readers read stay on one line.

- [#1915](https://github.com/chh-ay/sheetwrite/pull/1915) [`386e884`](https://github.com/chh-ay/sheetwrite/commit/386e8845bb68ce75c44631d0f704e823ac6024b7) Thanks [@chh-ay](https://github.com/chh-ay)! - A PivotChart's legend, title and plot sit clear of its field buttons, as Excel lays them out: a bottom legend no longer starts under the axis field button. Core tells a chart renderer how much of the chart's top and bottom its controls cover through the new optional `MountedChart.reserve`, and `renderChartSvg` takes the same space as its `reserve` option.

- [#1783](https://github.com/chh-ay/sheetwrite/pull/1783) [`1fdfe81`](https://github.com/chh-ay/sheetwrite/commit/1fdfe81f05ad5caeb02166da45d1b80d15438744) Thanks [@chh-ay](https://github.com/chh-ay)! - A PivotTable's compact row labels are left-aligned whatever their type, as Excel's are: a year, a date or another number in a compact row field now starts at the left of its cell, at its level's indent, like the text labels around it, and so does the Grand Total label. Outline and tabular row labels and column labels keep their type's alignment, so numbers there still sit right.

- [#1597](https://github.com/chh-ay/sheetwrite/pull/1597) [`0ca9544`](https://github.com/chh-ay/sheetwrite/commit/0ca9544f5bca34eaf2880f5a5464ef26558e859b) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot item's +/- button is drawn as Excel draws it. It sits a clear gap (0.3 em) before its label, is centred on the label's digits, and is about 1.1 times their height, never under 9 px at 100 %. It scales with the font and the zoom and lands on device pixels. Its lines, in the label's colour, are one pixel at 100 % and thicken with the zoom, so they stay crisp. A finger hits it anywhere in the row before the label; a mouse hits the box and a small margin. Labels without a button keep their place.

- [#1718](https://github.com/chh-ay/sheetwrite/pull/1718) [`2c274b1`](https://github.com/chh-ay/sheetwrite/commit/2c274b146501d8be55fdc84b9973e1fc2771d10a) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables group, sort, name and share caches as Excel does.
  
  - A number grouping's last range takes its end: 0 to 8 by 2 makes `0-1`, `2-3`, `4-5`, `6-8` and `>8`. Over values that are not all whole, a range ends where the next starts (`0-2`, `2-4`).
  - A sort by value in an item of a grouped field, such as the year 2027, now sorts by that item when the sort comes from an Excel file. A saved date or number grouping keeps its items in place in Excel, so the sort reads the item it names.
  - Every saved value field has a name, its caption by default ("Sum of Units", "Sum of Units2"), so Excel heads its values. A Count Numbers field is captioned "Count of Units", as in Excel.
  - PivotTables of one source with the same groupings and calculated fields are saved on one pivot cache, so a slicer connected to all of them filters all of them in Excel.

- [#1586](https://github.com/chh-ay/sheetwrite/pull/1586) [`109e825`](https://github.com/chh-ay/sheetwrite/commit/109e82528b6220020bfd0a4e87fb9d54be3a9b44) Thanks [@chh-ay](https://github.com/chh-ay)! - The PivotTable Fields list and the chart panel name a grouped field by its name or Excel's default caption ("Months (Date)", "Region2") and a calculated field by its name, instead of "Field 16385".

- [#1608](https://github.com/chh-ay/sheetwrite/pull/1608) [`ce26fd2`](https://github.com/chh-ay/sheetwrite/commit/ce26fd28800b965bf4dc2dfd5231dbb4c033496a) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTable Analyze › Field List shows as pressed only while the field list is open: closing the list with the button, its close button or Escape now releases the button, as in Excel. Any ribbon toggle that reflects a side panel refreshes when the panel opens or closes.
  
  Design › PivotTable Styles draws None as a small grid in the sheet's gridline colour, so the gallery no longer shows an empty space before Pivot Style Light 16.

- [#1447](https://github.com/chh-ay/sheetwrite/pull/1447) [`ab11331`](https://github.com/chh-ay/sheetwrite/commit/ab11331359a1c6cb954747e376bd4a6d5c76eba0) Thanks [@chh-ay](https://github.com/chh-ay)! - The PivotTable Fields panel works like Excel's field list. Each field has a checkbox: ticking a number field adds it to Values as a Sum, ticking a text, date or logical field adds it to Rows, and unticking a field removes it from every area. A Search box filters the fields, and the Text/Number chips are gone. A number field counts as a date when its column has the date type or its cells use a date number format, so date columns go to Rows instead of being summed. The Filters and Columns areas sit beside Rows and Values, so all four show at once (a phone stacks them, compactly), and an area shows "Drag fields here" only while it is empty. Area entries are chips whose ▾ menu has Excel's Move Up, Move Down, Move to Beginning, Move to End, Move to Report Filter, Row Labels, Column Labels or Values, Remove Field and Field Settings… or Value Field Settings… (custom name, aggregation and number format); measures reorder within Values too. Each change is announced to screen readers.

- [#1574](https://github.com/chh-ay/sheetwrite/pull/1574) [`4ba3576`](https://github.com/chh-ay/sheetwrite/commit/4ba3576a8f29383b1fc630a458ed241a23221416) Thanks [@chh-ay](https://github.com/chh-ay)! - A change to a pivot's filters alone, such as a slicer click, no longer rebuilds the pivot from the start. The engine tests the new keep-lists, date filters and label filters once per source row; when few rows change, as when a Ctrl+click in a slicer brings one item back, only those rows leave or enter their groups. When moving them would cost more than grouping the rows that are left, the pivot is grouped again from that same pass. A pivot whose filters keep fewer than a quarter of its source rows, as after a click that keeps one item, is built again as before, which costs less than the pass.
  
  Pivots take Excel's Date Filters › Between as `PivotDefinition.dateFilters`: each `PivotDateFilter` keeps the source rows whose field holds a date from `start` through `end`, whole days, on any source field. Clear Filter From and the filter glyph of a field button include it.

- [#1837](https://github.com/chh-ay/sheetwrite/pull/1837) [`ffd6e1e`](https://github.com/chh-ay/sheetwrite/commit/ffd6e1e4c3fe6e3516b29c2c9661e948381a5e85) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTable grand totals read and write as Excel means them. Excel writes its Grand Totals "On for Rows Only" (the Grand Total column at the right, no Grand Total row) as `rowGrandTotals="0"`, and "On for Columns Only" (the Grand Total row at the bottom, no Grand Total column) as `colGrandTotals="0"`. XLSX import and export had the two attributes the other way round, so a pivot from Excel with one of those choices showed the other one in Sheetwrite, and its output could show `#SPILL!` where the swapped total row ran past the sheet. A pivot's `rowTotals` and `columnTotals` keep their meaning; the docs of both now name the attribute Excel writes.
  
  An XLSX file written by an earlier Sheetwrite has the two attributes swapped for a pivot that showed only one of its grand totals, so such a file now opens with the other one, as Excel opens it.

- [#1591](https://github.com/chh-ay/sheetwrite/pull/1591) [`c086223`](https://github.com/chh-ay/sheetwrite/commit/c0862237cf8292f1da51580eb5a17a608688bf2a) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Excel's Group, Calculated Field and Sort commands for pivots. PivotTable Analyze gains Group Selection, Ungroup and Group Field, and Fields, Items, & Sets › Calculated Field…. The PivotTable menu gains Group… and Ungroup… on item labels, and Sort (Smallest to Largest, Largest to Smallest, More Sort Options…) on values. There are three new dialogs: Grouping (Starting at, Ending at, and By, for dates or numbers), Insert Calculated Field (Name, Formula, Fields with Insert Field, Add, Modify, Delete) and Sort (Field) (Manual, or Ascending or Descending by the labels or a value field). A report filter at "(All)" now shows a plain dropdown button, as Excel does, instead of the filtered one.

- [#1471](https://github.com/chh-ay/sheetwrite/pull/1471) [`8bcdd0b`](https://github.com/chh-ay/sheetwrite/commit/8bcdd0b464544a7adfa3100823d0cc1e72cee906) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables show Excel's header and its field dropdowns. The header reads as Excel's does: the value field's caption ("Sum of Revenue") in the corner, "Column Labels" above the column items, "Row Labels" above the row items (each field's name in a tabular pivot), and "Grand Total" for the totals. Those header cells have filter buttons, which a click or Alt+Down opens: the AutoFilter dropdown with Select field, Sort A to Z and Z to A, Clear Filter, Label Filters (Date Filters on a date field), Value Filters with Top 10, and the item list with Search. Each choice changes the pivot's definition in one undo step, and a filtered field's button shows the filter glyph. Pivot definitions gain `labelFilters` and `valueFilters`, which the engine applies; value filters rank items among their siblings and leave filtered items out of the totals, as Excel does. XLSX files read and write them as native pivot filters. A value field named like a source field is refused with Excel's "PivotTable field name already exists."

- [#1488](https://github.com/chh-ay/sheetwrite/pull/1488) [`c74ea48`](https://github.com/chh-ay/sheetwrite/commit/c74ea48411079159178d7eb6e0be9341a73b1957) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › PivotTable works like Excel's Create PivotTable dialog. With one cell selected, the source is the current region around it (the block Ctrl+A selects), not the single cell. The dialog shows that source in a Table/Range box that you can edit: a table name or a range such as `Sheet1!$A$1:$D$20`. It also offers "Use this workbook's Data Model" and "Add this data to the Data Model". A new sheet for the pivot goes to the left of the active sheet. Inserting a second pivot on a dashboard works again; dashboard pivots write no cells, so they never collide. A pivot placed on another pivot's output is refused with Excel's "A PivotTable report cannot overlap another PivotTable report." A pivot with no fields shows Excel's box with its name and "To build a report, choose fields from the PivotTable Field List". When a pivot's output needs more rows or columns than its sheet has, the sheet grows to fit, in the same undo step, instead of showing #SPILL!. The engine's new `pivotExtents` export reports the size each pivot's output needs.

- [#1448](https://github.com/chh-ay/sheetwrite/pull/1448) [`e8b4303`](https://github.com/chh-ay/sheetwrite/commit/e8b430313b95459e59d74d4fd46abb8cfa117e14) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot row and column labels show their source field's number format, as Excel does: a date field in Rows lists dates instead of serial numbers such as 45662, and currency or percent labels keep their format. A field's format is its first data cell's, else its column's. Compact layout shows every row field in one label column, so the engine's new `pivotRowDepths` export tells which field each output row belongs to. The labels take their format on the grid, in a dashboard's pivot view, in a PivotChart's categories and series names, and in the cells an XLSX export writes for a pivot's output. A native pivot in an exported XLSX file records each field's format on its cache field, as Excel does. Value cells keep their value field's format.

- [#1534](https://github.com/chh-ay/sheetwrite/pull/1534) [`00ece02`](https://github.com/chh-ay/sheetwrite/commit/00ece0286377c6b2dc79c7f38181302e9553f38d) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Excel's Field Settings dialog for row and column fields (Custom Name, Subtotals, and Layout & Print: outline, compact or tabular form, subtotals at the top, repeated item labels, a blank line and a page break after each item), the Show Values As tab of Value Field Settings, and Product, StdDev, StdDevp, Var and Varp in Summarize Values By. PivotTable Options gains the compact form indent, "For error values show", "For empty cells show", "Display field captions and filter drop downs" and "Enable show details". Design gains Show in Outline Form, Repeat All Item Labels and Do Not Repeat Item Labels, Subtotals at the bottom or at the top of each group, and Blank Rows; Analyze gains Field Headers. Analyze › Select › Labels and Values, Values and Labels leave out the report filter rows, as Excel's do.

- [#1553](https://github.com/chh-ay/sheetwrite/pull/1553) [`fceeeda`](https://github.com/chh-ay/sheetwrite/commit/fceeedaca6fe4f9d88eed3d39b790a3a5262e0d0) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import and export keep a pivot's grouped fields, every Show Values As calculation, calculated fields and sorts by value as a native PivotTable, so a file from Excel opens with the same pivot and saves back as one. Date groupings (years, quarters, months, days, runs of days, hours, minutes, seconds) and number ranges are written as Excel's `fieldGroup` with `rangePr` and its items; a grouping that names its source field is that field's own, as Excel's Group Field makes it. Group Selections are written with `discretePr`. Show Values As writes its base field and base item, (previous) and (next) included, and Excel 2010's calculations (% of Parent Row, Column or Total, % Running Total In and the ranks) as an `x14:dataField`, so those pivots no longer stay in Sheetwrite metadata. Calculated fields are cache fields with a `formula`, a sort by value an `autoSortScope` that names the value field and the item it sorts in, and each written cache carries the x14 `pivotCacheId` that slicer caches name. Pivots the reader could not map before for these reasons now import as definitions; a pivot whose grouped items Excel lists in a manual order still stays an opaque part.

- [#1477](https://github.com/chh-ay/sheetwrite/pull/1477) [`6b2b6eb`](https://github.com/chh-ay/sheetwrite/commit/6b2b6eb4c14c55c9f06992c515708659f96ead4a) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › Chart with the active cell in a pivot now adds a PivotChart of that pivot, as Excel does, instead of a chart of the selected cells. A chart of a pivot's cells plotted the grand total row as a point and dropped a month whenever a filter removed a row; a PivotChart plots every item the pivot keeps and never a subtotal or grand total. A PivotChart over a pivot with one value field names each series by its column items, such as "Americas", as Excel's legend does, without the value caption. The analysis showcase's chart is now a PivotChart.

- [#1542](https://github.com/chh-ay/sheetwrite/pull/1542) [`2c3d30f`](https://github.com/chh-ay/sheetwrite/commit/2c3d30f933b428b1847fe984fccdb76ea428ddc0) Thanks [@chh-ay](https://github.com/chh-ay)! - A Show Values As share now shows as a percentage everywhere the pivot's values appear. A value field shown as % of Column Total, for example, reads 8.00% instead of 0.08:
  
  - on a PivotChart's value axis, as Excel's linked-to-source axis shows it;
  - in a dashboard's pivot view;
  - in the cells an XLSX export writes for a dashboard pivot or a pivot kept in metadata.
  
  A native XLSX pivot now writes % of Row Total, % of Column Total, % of Grand Total and Index as the data field's `showDataAs`, and a share without its own format as the built-in `0.00%` format, as Excel writes them; import reads them back. A pivot that uses another Show Values As calculation stays in Sheetwrite metadata, with a warning, instead of a native pivot that would show plain sums.

- [#1516](https://github.com/chh-ay/sheetwrite/pull/1516) [`80a56f1`](https://github.com/chh-ay/sheetwrite/commit/80a56f1d541e14750551f5e15086760cea82aed2) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved query loads a date column in the short date of the target column's `numberLocale`, `m/d/yyyy` in US English and by default, as Excel loads a date in the locale's short date, instead of `yyyy-mm-dd`. `shortDateFormat(locale)` in `@sheetwrite/core` returns that format.

- [#1885](https://github.com/chh-ay/sheetwrite/pull/1885) [`8f8eec3`](https://github.com/chh-ay/sheetwrite/commit/8f8eec3ad9ecef939d4d69a0dd259f45720e38e5) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell that refers to a cell of another sheet (a `ref` value) is cleared when that sheet is removed, keeping its style, as it already is when the target's row or column is deleted. It used to stay behind showing `#REF!` with no target, and while it did, editing a range that held it threw "history snapshot contains an unknown reference target" and `releaseEngineMemory()` failed with "invalid transferred formula". Undoing the removal brings the reference back as before.

- [#1926](https://github.com/chh-ay/sheetwrite/pull/1926) [`331eb72`](https://github.com/chh-ay/sheetwrite/commit/331eb72a697f75152f577473f79f7748d4462cab) Thanks [@chh-ay](https://github.com/chh-ay)! - Removing a sheet turns the references to it in the formulas of other sheets' conditional formats and data validation rules into `#REF!`, as Excel does: `=Data!$A$1>5` becomes `=#REF!>5`, and the rest of the formula stays as written. Before, the formula kept naming the removed sheet. Undoing the removal restores the formulas.
  
  New engine function `removeFormulaSheet(source, sheet)` returns formula text with its references to a sheet replaced by `#REF!`.

- [#1940](https://github.com/chh-ay/sheetwrite/pull/1940) [`0f5a0be`](https://github.com/chh-ay/sheetwrite/commit/0f5a0be8e1aad5b9c6e4e3318987a346fafc3a9f) Thanks [@chh-ay](https://github.com/chh-ay)! - Renaming a sheet writes the new name into the formulas of conditional formats and data validation rules that name it, as Excel does: after `Data` becomes `Sales Data`, `=Data!$A$1>5` reads `='Sales Data'!$A$1>5`. Before, these formulas kept the old name, which no sheet has any more, in the rule dialogs, in a saved document and in an XLSX export. Undoing the rename restores the formulas as they were written.

- [#1610](https://github.com/chh-ay/sheetwrite/pull/1610) [`512b514`](https://github.com/chh-ay/sheetwrite/commit/512b5147e8acbcea3c3ecb79086f462ca154be3d) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's checkboxes (Table Design › Table Style Options, PivotTable Design › PivotTable Style Options) and its labelled fields (Table Name, Slicer Caption, the slicer's button sizes) keep the gap between box and label that dialogs keep, instead of 1.6 px. Conditional Formatting's rule dialogs (Greater Than, Between, Text That Contains and the others) set their prompt apart from the value boxes, as Create Table does.
  
  A dialog's tabs wrap a label longer than their column between words, and no tab is narrower than its longest word, so on a phone PivotTable Options' "Layout & Format" and "Totals & Filters" no longer run into each other.

- [#1456](https://github.com/chh-ay/sheetwrite/pull/1456) [`6df4204`](https://github.com/chh-ay/sheetwrite/commit/6df4204e847d5691ec45f2e10538c4e525bdfec0) Thanks [@chh-ay](https://github.com/chh-ay)! - A large ribbon button's label no longer runs into the next button's. As in Excel, a label of several words sits under the icon on two lines, broken at a space, and the button is as wide as its longer line, so a long word such as **Relationships** in Data › Data Tools widens its button instead of running into **Measures**. A large dropdown's arrow ends the label's second line, so View › **Freeze Panes** no longer draws its arrow over the Window group's name.

- [#1859](https://github.com/chh-ay/sheetwrite/pull/1859) [`43afcaf`](https://github.com/chh-ay/sheetwrite/commit/43afcaf3146a35bbc3cceadf30784b3e3befb960) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone, the ribbon's More popup lists each folded group as its label over one wrapping row of its controls, with font name and size on one row, so a tab's folded groups take far less scrolling: Home's popup is 745 px tall instead of 1,009 at 390 px, and Data's 572 instead of 1,052. Every control stays a 44 px target and every label keeps its size. Desktop, a folded group's own popup and the command toolbar are unchanged.

- [#1800](https://github.com/chh-ay/sheetwrite/pull/1800) [`3e1b9ab`](https://github.com/chh-ay/sheetwrite/commit/3e1b9abb44de777a3e064c4fcf951db962c75d5d) Thanks [@chh-ay](https://github.com/chh-ay)! - Escape closes an open ribbon popup only while the focus is still where it was when the popup opened. Before, a popup left open on one grid (opened by a tap, which leaves the focus in the grid) took the Escape pressed in another grid's formula bar or cell editor on the same page, so that bar kept its draft instead of restoring the cell's value.

- [#1784](https://github.com/chh-ay/sheetwrite/pull/1784) [`7a96f49`](https://github.com/chh-ay/sheetwrite/commit/7a96f49c4b930a69efdcf661dced134ab8933e2f) Thanks [@chh-ay](https://github.com/chh-ay)! - Escape closes an open ribbon popup (More groups, a folded group, a gallery) wherever the focus is. Before, a popup opened by a tap stayed open on Escape: the tap leaves the focus in the grid, and only a popup that held the focus heard the key.

- [#1645](https://github.com/chh-ay/sheetwrite/pull/1645) [`4e9848a`](https://github.com/chh-ay/sheetwrite/commit/4e9848aa1f89666ab73c20a1bf4fe66826f60840) Thanks [@chh-ay](https://github.com/chh-ay)! - A folded ribbon group or More that holds boxes (the Slicer and Timeline tabs' Buttons and Size, Table Design's Table Name, PivotTable Name) lines them up as a form, with each label in one column and each box in the next, all one width, under a readable group heading. On a phone it fills the screen under the tab's name, with a close button, instead of floating above the ribbon. A slicer's or timeline's height, width and columns are number boxes: the unit shows after the box, and Excel's spin buttons and the Up and Down keys step a length by a hundredth of an inch and Columns by one.

- [#1947](https://github.com/chh-ay/sheetwrite/pull/1947) [`8f7de0d`](https://github.com/chh-ay/sheetwrite/commit/8f7de0dd4ee32f60776aa9b9fed389a5a1c09a86) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon and the toolbar fit again when their buttons change width while their own width stays the same: a stylesheet a dev server injects after the first layout, a web font that arrives late, or a theme with another font. Before, a cold first load could leave groups such as Styles and Cells as stacked small buttons at a width that shows them large. A load whose widths do not change keeps its first fit, so nothing moves. A change while a menu such as More is open waits until it closes, then fits.

- [#1478](https://github.com/chh-ay/sheetwrite/pull/1478) [`eeeb646`](https://github.com/chh-ay/sheetwrite/commit/eeeb646e3e6e3424c23bdee308b89ea7c3715e54) Thanks [@chh-ay](https://github.com/chh-ay)! - Large ribbon split buttons (Paste, Chart) now show their label and caret in the lower, clickable half, as Excel does, so that half is at least the pointer's target tall. The font, size and number format boxes' list buttons fill the box's height.

- [#1627](https://github.com/chh-ay/sheetwrite/pull/1627) [`50fbe2d`](https://github.com/chh-ay/sheetwrite/commit/50fbe2d87b005b5f1ad5494de9b81537e15ccc62) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's tab row controls (More tabs, Shortcuts, Compact and the collapse chevron) read as part of the row of tab labels: they take a tab's side padding, and Compact, pressed, shows a light accent tint instead of a heavy accent outline. On a touch screen they paint a box 8 px shorter than a tab, level with the tab labels, while a transparent area keeps the whole 44 px target, and a chevron alone is a whole target wide.

- [#1632](https://github.com/chh-ay/sheetwrite/pull/1632) [`27a1cb3`](https://github.com/chh-ay/sheetwrite/commit/27a1cb3034c355b755d2a0ab64ea776080921e46) Thanks [@chh-ay](https://github.com/chh-ay)! - Highlight Cells Rules › Greater Than, Less Than, Between and Equal To now open with a value already filled in from the selection, so the rule shows on the cells at once:
  - Greater Than, Less Than and Equal To: the midpoint of the selection's lowest and highest numbers;
  - Between: the points a quarter and three quarters of the way between them.
  
  The `highlight-rule-defaults` Excel check compares these values with Excel's.
  
  Slicer › Buttons › Width shows the width the buttons are drawn at while it is automatic, as Excel's does. It stays automatic until a width is typed.
  
  PivotTable Analyze has Excel's Filter group:
  - Insert Slicer and Insert Timeline open the same lists as Insert › Filters;
  - Filter Connections lists the slicers and timelines of the PivotTable's data source and connects or disconnects them, in one undo step.

- [#1945](https://github.com/chh-ay/sheetwrite/pull/1945) [`6109c19`](https://github.com/chh-ay/sheetwrite/commit/6109c1962360cf59dfbb870dd0d2188b4ddad346) Thanks [@chh-ay](https://github.com/chh-ay)! - On a 320 px phone the small conditional formatting dialogs (Greater Than, Less Than, Between and the rest) keep their value and format fields inside the dialog, in line with its title; a format name too long for the width ends in an ellipsis.

- [#1938](https://github.com/chh-ay/sheetwrite/pull/1938) [`b46ae55`](https://github.com/chh-ay/sheetwrite/commit/b46ae554602e9d1d3a661ca0a6bc098ddf90e674) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone narrower than 360 px, a dialog with five or more actions of its own, such as the Conditional Formatting Rules Manager, sets them two across, so each label, "Duplicate Rule" included, stays on one line.

- [#1640](https://github.com/chh-ay/sheetwrite/pull/1640) [`d0832d3`](https://github.com/chh-ay/sheetwrite/commit/d0832d3e23735a183e576110d2b0c43caa586a32) Thanks [@chh-ay](https://github.com/chh-ay)! - The Conditional Formatting Rules Manager's list is a list surface like the dialogs' other lists: a rounded frame with padding, a smaller muted header over a divider, a hairline between rules and the selection tint on the selected rule. On a phone each rule is a two-line item: its name, ending in an ellipsis when long, beside its format sample, then "Applies to" and the reference, underlined as editable, with Stop If True as a labelled check whose label is the whole target.
  
  A focused field (a dialog's text box or list, a ribbon box, the name box, the formula bar) recolours its own frame: the border turns to the focus colour with a hairline against it, one 2 px band, instead of a ring outside a grey border. In the small conditional-format dialogs, "with" is at body size on the fields' baseline and wraps together with the format list.

- [#1778](https://github.com/chh-ay/sheetwrite/pull/1778) [`da6c17f`](https://github.com/chh-ay/sheetwrite/commit/da6c17ff6964b4d0a0051d51d8635a78283bc395) Thanks [@chh-ay](https://github.com/chh-ay)! - The Conditional Formatting Rules Manager keeps every rule's row at its full height when a sheet has more rules than its list shows, and the list scrolls. Before, with about eight rules or more the rows shrank instead: on a desktop each rule's Applies to field ran over the next row, and on a phone the rule names and ranges overlapped.

- [#1762](https://github.com/chh-ay/sheetwrite/pull/1762) [`d1ac2a3`](https://github.com/chh-ay/sheetwrite/commit/d1ac2a3352dfd136e6376d3782577e65cfe36223) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone, the Conditional Formatting Rules Manager's rows are whole pixels tall where the browser has CSS `round()`, so the Applies to field that a selected rule opens starts on a whole pixel and draws crisply instead of shifting by a pixel between renders.

- [#1913](https://github.com/chh-ay/sheetwrite/pull/1913) [`5eed4db`](https://github.com/chh-ay/sheetwrite/commit/5eed4db2a5e0b34e5afc45717299f96a14ef28d7) Thanks [@chh-ay](https://github.com/chh-ay)! - The selected sheet tab shows whole between the strip's scroll arrows once the page has settled, as in Excel. On a phone the strip scrolled the tab into view only when it first drew, before the page's width and fonts had settled, so a tab such as "Summary" could stay half under the trailing arrow. Now the strip shows the active tab whole again whenever the strip or the tab changes size.

- [#2005](https://github.com/chh-ay/sheetwrite/pull/2005) [`479df2d`](https://github.com/chh-ay/sheetwrite/commit/479df2dea1e1fa08ee69a4663118c799a3d50edd) Thanks [@chh-ay](https://github.com/chh-ay)! - Writing a value without a style is faster again: the write keeps the cell's style by reading only its style id, not the whole cell. A thousand single-cell edits on a million-row sheet take about 13% fewer instructions. The engine has a new `CellStore.cellStyleId(sheet, row, col)` read for it.

- [#1878](https://github.com/chh-ay/sheetwrite/pull/1878) [`5b7997e`](https://github.com/chh-ay/sheetwrite/commit/5b7997ec320ab974b94b9a3c73cd3f12da6633bb) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo works again after a sheet was removed and brought back. When the removal was undone, or another collaborator restored the sheet, two things stayed broken: undoing an earlier edit of a range that holds a cell reference to that sheet did nothing, and a conditional format whose formula reads that sheet stopped applying. A sheet that comes back now keeps the engine handle it had (the engine's new `reviveSheet`), so the earlier undo steps and the rule read it again.
  
  A new sheet never takes the ID of a removed one. `grid.addSheet` without an `id`, Copy Sheet, New Dashboard and the PivotTable dialogs make up an ID that no sheet of the grid has had, where they used to reuse the first free one (`sheet`, `sheet-2`). An `id` the host passes is used as before; the ID of a removed sheet means that sheet and brings its identity back, so pass it only to add that sheet back.

- [#1465](https://github.com/chh-ay/sheetwrite/pull/1465) [`8fd2f1a`](https://github.com/chh-ay/sheetwrite/commit/8fd2f1a9bc8e05562ee7e4d1072c2397ac7f4bff) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula can read a name scoped to another sheet through that sheet, as in Excel: `=OStrip1!FOREX` or `='5 Day Roll'!RollLiquids` reads the sheet's own name, then the workbook's. Before, such a formula did not parse and showed `#VALUE!`, also in an imported XLSX file. The formula follows a rename of the sheet, in a cell and in a defined name's formula, and reads `#REF!` once the sheet is deleted. The name box goes to a sheet-qualified name too.

- [#1566](https://github.com/chh-ay/sheetwrite/pull/1566) [`d3908a9`](https://github.com/chh-ay/sheetwrite/commit/d3908a9b2a9ef0dc6b76d2d8de6d915b3ff2bedc) Thanks [@chh-ay](https://github.com/chh-ay)! - Each sheet keeps its own zoom, as in Excel, from 10 % to 400 % (`grid.setZoom` accepts 0.1 to 4; it was 0.5 to 2). A sheet opens at its saved `Sheet.zoom`, such as an XLSX file's `zoomScale`, and `grid.exportSnapshot()` and an XLSX export of the grid save the zoom each sheet was set to. Zoom is view state: it makes no undo step and no collaborator sees it.

- [#1612](https://github.com/chh-ay/sheetwrite/pull/1612) [`c02543d`](https://github.com/chh-ay/sheetwrite/commit/c02543d9d1122ff21293a983c2076f22fd94eff2) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's Change Colors, Chart Styles and Slicer Styles galleries show their colours when the ribbon is part of the spreadsheet shell. The default chart colours, `--sheetwrite-chart-default-1` to `--sheetwrite-chart-default-6`, are set on `.sheetwrite-shell` as well as on the grid, in the light and dark themes, so a gallery that opens in the shell, outside the grid, draws each palette instead of empty tiles. A host's own `--sheetwrite-chart-1` to `-6` still win over them.

- [#1864](https://github.com/chh-ay/sheetwrite/pull/1864) [`e4d3165`](https://github.com/chh-ay/sheetwrite/commit/e4d3165d159d8d72e24a720cede7661255e43890) Thanks [@chh-ay](https://github.com/chh-ay)! - On a phone, a long selection status no longer squeezes the spreadsheet shell's sheet tabs until the scroll arrows and + cover the active tab. The tab strip keeps room for its arrows, its + and the active tab whole, unless that would cut into the status's cell mode. The status gives way first and drops its parts, as it already did on wider screens.

- [#1459](https://github.com/chh-ay/sheetwrite/pull/1459) [`f2fb98b`](https://github.com/chh-ay/sheetwrite/commit/f2fb98b742cb78ef8c6c8270b4aaf96e9e996ae6) Thanks [@chh-ay](https://github.com/chh-ay)! - A note shown with Show/Hide Note is saved with the workbook, as in Excel. `CellNote.visible` holds it, and the `setNote` operation's `visible` sets it as one undoable change. Editing a note's text keeps it shown or hidden. XLSX export writes a shown note as Excel does, with `<x:Visible/>` in its VML shape, and import reads it, so a note shown in Excel shows in the grid. Show All Notes stays a display setting for the session.
  
  On a phone, the ribbon's More tabs menu no longer closes as it opens when the page is scrolled to the ribbon: its popups are fixed before they are attached, so the browser's scroll anchoring no longer scrolls the page under them.

- [#1540](https://github.com/chh-ay/sheetwrite/pull/1540) [`001e69c`](https://github.com/chh-ay/sheetwrite/commit/001e69c6e24f70b74c656ca818f830461c0b5c26) Thanks [@chh-ay](https://github.com/chh-ay)! - Each side panel remembers its own width for the session: widening Queries & Connections no longer widens the PivotTable field list, and each panel opens again at the width it was given. A query step too long for its field shows its whole text in a tooltip.

- [#1538](https://github.com/chh-ay/sheetwrite/pull/1538) [`eff3f39`](https://github.com/chh-ay/sheetwrite/commit/eff3f39ddaebda5b98749de70e3921b099298b76) Thanks [@chh-ay](https://github.com/chh-ay)! - Scroll sheets with cell borders faster. A sideways scroll now shifts the last frame and paints only the columns it exposes, as it already did for sheets without borders. Next to the seam where the shift cut border lines in half, it repaints back to a cell edge. Each frame strokes each kind of border line once, over every cell's fill, as Excel draws borders.

- [#1948](https://github.com/chh-ay/sheetwrite/pull/1948) [`6b6ae7b`](https://github.com/chh-ay/sheetwrite/commit/6b6ae7b3d2f521c029fcac66571a6e56a2d89af5) Thanks [@chh-ay](https://github.com/chh-ay)! - A sideways scroll paints the same pixels as a full repaint where a number ends on the row headers' edge: with subpixel text (Chromium on Linux and Windows), the faint edge of its last glyph no longer differs between the two.

- [#1451](https://github.com/chh-ay/sheetwrite/pull/1451) [`f546bcc`](https://github.com/chh-ay/sheetwrite/commit/f546bcc4a087ce727fee59ebce3f0ec68a9d4f92) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells' Fill tab no longer leaves an empty band above the buttons: its Sample takes the height the palette leaves, and the tabs keep the tallest tab's height. On a phone, a swipe over an open Font or Border colour palette scrolls the dialog, so Standard Colors and More Colors… come into reach without a scroller of the palette's own. The Keyboard shortcuts panel's column headers, kept for screen readers on a phone, stay within their row.

- [#1727](https://github.com/chh-ay/sheetwrite/pull/1727) [`9957ee8`](https://github.com/chh-ay/sheetwrite/commit/9957ee81337b0c126627fbe076a24fe18e48a652) Thanks [@chh-ay](https://github.com/chh-ay)! - `toXlsxWorkbook` and `toXlsxWorkbookStream` given a plain workbook snapshot now write the rows its AutoFilters and table filters hide as hidden rows, as they already did for a grid. Excel shows every row of a filtered table whose rows are not hidden, so a workbook read from Excel and saved again showed its table unfiltered, though its slicer still selected North.

- [#1510](https://github.com/chh-ay/sheetwrite/pull/1510) [`836b309`](https://github.com/chh-ay/sheetwrite/commit/836b309458dec84f26153f9b8f0f0fb0cfd80482) Thanks [@chh-ay](https://github.com/chh-ay)! - Data › Custom Sort opens Excel's modal Sort dialog instead of the Sort side panel: Add Level, Delete Level, Copy Level, Options… and "My data has headers" over a table of levels (Sort by, then Then by; Column, Sort On and Order). A new level starts with no column, as in Excel; a number column sorts Smallest to Largest and a date column Oldest to Newest. OK sorts the selection or the current region as one undoable step, and Cancel or Escape closes the dialog and gives the grid its focus back. The engine sorts by cell value, without case and top to bottom, so Sort On offers Cell Values only and Options… has no Case sensitive or Orientation choice; it holds "Sort view only" instead. The panel's Range box is gone, as Excel's dialog has none: select the range before opening the dialog.

- [#1582](https://github.com/chh-ay/sheetwrite/pull/1582) [`58e9672`](https://github.com/chh-ay/sheetwrite/commit/58e96727b44b735d37e0d238a287eb39304892d0) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart shows in every pane of a split or frozen panes that shows part of it, each copy clipped by its pane, as Excel draws objects, and a press on any copy selects, moves or resizes the chart. The fill handle shows only while the active cell's corner shows in its pane, so a split or frozen pane scrolled past the active cell no longer draws it over another pane.

- [#1458](https://github.com/chh-ay/sheetwrite/pull/1458) [`3a329df`](https://github.com/chh-ay/sheetwrite/commit/3a329df6e4d7235cdaf389c608ab4d17ce68c0e5) Thanks [@chh-ay](https://github.com/chh-ay)! - With a formula's error value, such as `#DIV/0!`, among the selected cells, the status bar shows only Count, as Excel does: Excel can't total cells that hold an error, so it shows no Sum or Average. Before, the error counted as text and Sum and Average showed the other cells' totals. `SelectionSummary` has a new `errorCount` field, so a status bar of your own can do the same.

- [#1554](https://github.com/chh-ay/sheetwrite/pull/1554) [`334c2c3`](https://github.com/chh-ay/sheetwrite/commit/334c2c3891666a6cd61be6c317509996fe47666c) Thanks [@chh-ay](https://github.com/chh-ay)! - On macOS, Shift+F10 and the context menu key on a sheet tab scroll arrow now list every sheet, as they already did elsewhere: browsers there send no `contextmenu` event for those keys, so the arrows now handle the keys themselves. The tab strip also no longer shows a scrollbar. Its arrows replace it, as in Excel, and on macOS an overlay scrollbar used to show over the arrows after each scroll and take the next click on their lower half.

- [#1507](https://github.com/chh-ay/sheetwrite/pull/1507) [`04c54bb`](https://github.com/chh-ay/sheetwrite/commit/04c54bb17f30f434a7557f99c77d89c03ccaff82) Thanks [@chh-ay](https://github.com/chh-ay)! - Draw Excel's table styles: the Light, Medium and Dark built-in styles (TableStyleMedium2 by default) with header row, banded rows and columns, first and last column and total row, in the grid's theme and under the cells' own formats; imported tables draw in their style. Add Home › Styles › Format as Table with Excel's style gallery, `grid.actions.createTable({ style })`, and the Table Design tab while the active cell is in a table: Table Name, Resize Table, Header Row, Total Row, Banded Rows, First Column, Last Column, Banded Columns, Filter Button and Quick Styles.

- [#1873](https://github.com/chh-ay/sheetwrite/pull/1873) [`483acf1`](https://github.com/chh-ay/sheetwrite/commit/483acf1f1ad6ab01325f797581400a448784b9f7) Thanks [@chh-ay](https://github.com/chh-ay)! - A timeline's band of periods fades the end that hides periods, as a dialog's tab strip does, so on a phone, where the band's scroll bar is hidden, a period cut by the edge shows that more follows.

- [#1468](https://github.com/chh-ay/sheetwrite/pull/1468) [`6f99b7e`](https://github.com/chh-ay/sheetwrite/commit/6f99b7eea921e894b996bc9e7c7de26dbb0e2ffa) Thanks [@chh-ay](https://github.com/chh-ay)! - On a touch screen, a tap on the active cell opens Excel mobile's action bar instead of the desktop menu: one row of Cut, Copy, Paste, Clear, Fill (Down, Right), Insert, Delete and New Note or Edit Note, centred above the selection (below it when there is no room), with More for the rest of the menu. Commands that do not fit the screen's width move into More. Each is a 44 px target, and menus on a touch screen no longer show keyboard shortcuts such as Ctrl+X.

- [#1599](https://github.com/chh-ay/sheetwrite/pull/1599) [`8cb9d10`](https://github.com/chh-ay/sheetwrite/commit/8cb9d10bc91ac0ade476a8bafbf7ad33a29f41c6) Thanks [@chh-ay](https://github.com/chh-ay)! - On a touch screen, dialog buttons are lighter: a 36 px box with a radius to match and balanced side padding, flat (a tint, no outline) unless primary, danger, pressed or checked, while a transparent area around the box keeps the whole 44 px target. A button in a row of fields keeps its own width instead of growing to a field's share.
  
  On a phone, the Rules Manager's and the Sort dialog's actions sit in a grid of equal cells instead of wrapping into ragged rows, a rule's Applies to reads as text until tapped, and the Rules Manager's header keeps to one line. Lists and other pickers keep their outline. Desktop dialogs do not change.

- [#1779](https://github.com/chh-ay/sheetwrite/pull/1779) [`b029139`](https://github.com/chh-ay/sheetwrite/commit/b0291393371f76b63734fb2b9305accffae2f6d5) Thanks [@chh-ay](https://github.com/chh-ay)! - On a touch screen a button, row, tab or field no longer keeps its hover look after a tap. Hover styles now apply only where the device can hover (`@media (hover: hover)`); pressed and selected looks are unchanged.

- [#1457](https://github.com/chh-ay/sheetwrite/pull/1457) [`1645699`](https://github.com/chh-ay/sheetwrite/commit/164569938439f03e61db7b1c667a1e644e83497f) Thanks [@chh-ay](https://github.com/chh-ay)! - Touch users can edit charts and reach the cell menu without a long press, which iOS does not turn into a menu. On a touch screen, a selected chart shows an Edit chart button that opens the Chart panel, and a tap on the selected chart opens its menu (Edit chart, Delete chart). A tap on the active cell opens the cell menu over the selection, as in Excel for iPad, so New Note, Edit Note, Show Field List and the other menu commands work on an iPhone or iPad; a double tap still edits. The cell menu also gains Excel's Open Hyperlink on a linked cell, which emits `hyperlink-activate` as Ctrl+click does, and is left out when `hyperlinkActivation` is `"disabled"`.

- [#1774](https://github.com/chh-ay/sheetwrite/pull/1774) [`654cddc`](https://github.com/chh-ay/sheetwrite/commit/654cddcf6c7070f351eb3747df7b70074019d662) Thanks [@chh-ay](https://github.com/chh-ay)! - On an iPhone or iPad, a tap on an item of a dropdown list chooses it. Before, in Safari the tap did nothing in the dialogs' dropdowns (Sort, Format Cells, Format Axis and the others), in a data validation list and on the Auto Fill Options button: the list kept its field's focus by cancelling the press's `pointerdown`, and WebKit sends no click after a touch whose `pointerdown` was cancelled. The lists now cancel `mousedown`, as the menus do, so a mouse press still leaves the focus where it was.

- [#1816](https://github.com/chh-ay/sheetwrite/pull/1816) [`4a9e4b1`](https://github.com/chh-ay/sheetwrite/commit/4a9e4b1d93a56f19c549d25bc4d1c940a5abfd3c) Thanks [@chh-ay](https://github.com/chh-ay)! - Controls fit and line up. A large split button's label (Paste, Chart, PivotChart, Measures) is no longer cut at the top and bottom. A panel's section headings now start at the same edge as their fields; menu headings keep their indent. On a touch screen, a button with a short label such as OK or Zoom in is at least 44 px wide, the Vertical text sample in Format Cells is at least 44 px wide, and each key chip in Keyboard shortcuts and its remove icon is a 44 px target. In a panel's lists, the focus ring of a list row is drawn inside the row, so the list's frame no longer covers it.

- [#1486](https://github.com/chh-ay/sheetwrite/pull/1486) [`fb1e34f`](https://github.com/chh-ay/sheetwrite/commit/fb1e34fc6f989651dd7bf2c1c94387f91e0739c5) Thanks [@chh-ay](https://github.com/chh-ay)! - Transactions are all-or-nothing. When the engine refuses an operation (moving part of a table or PivotTable, or splitting a merged cell), the whole transaction returns `rejected` with the operation's index, and the operations before it are rolled back. This applies to local transactions, remote operations and undo and redo. Before, those operations were dropped and the rest applied. A lone refused operation now returns `rejected` instead of `noop`.

- [#1497](https://github.com/chh-ay/sheetwrite/pull/1497) [`6b81a48`](https://github.com/chh-ay/sheetwrite/commit/6b81a4851ad07f9d2096e111b5dce8df2c8a095a) Thanks [@chh-ay](https://github.com/chh-ay)! - Aggregates over whole columns work on sheets as tall as Excel's, as in Excel, which has no range-size error. `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN`, `MAX`, `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS`, `MINIFS` and `SUMPRODUCT` over ranges of values now read the cells in place with no cell limit; `=SUM(A:E)` on a sheet of 1,048,576 rows returned `#NUM!` before. A function that copies its range values, such as `MEDIAN`, still stops at 4,194,304 cells with `#NUM!`. CSV and TSV import and export accept Excel's 1,048,576 rows and 4,194,304 cells, as XLSX does (both were 1,000,000).

- [#1618](https://github.com/chh-ay/sheetwrite/pull/1618) [`9361190`](https://github.com/chh-ay/sheetwrite/commit/936119048ab69aefcace36bdd1e98733c4e36f00) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid repaints the cells a recalculation changes when no edit caused it: an engine family arriving (a pivot or a data-model pivot that waited for the pivot family, and the formulas that read it) or volatile functions recomputing. Before, a pivot whose family loaded after the first frame stayed blank, and a `GETPIVOTDATA` read showed its loading bar, until something else made the grid read its cells again.

- [#1466](https://github.com/chh-ay/sheetwrite/pull/1466) [`10e8364`](https://github.com/chh-ay/sheetwrite/commit/10e8364f2c146c48c471e8daadfea1237f7cfcf6) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file exported from a grid or store carries each formula's current value, as Excel writes it: numbers as they are, text with `t="str"`, booleans with `t="b"` and errors with `t="e"`. Protected View, file previews and readers that don't calculate, such as openpyxl with `data_only=True`, showed those cells empty before. A circular reference, which Sheetwrite shows as `#CYCLE!`, is written as 0 with no error, as Excel shows it, and a value still loading is left for Excel to calculate. Excel still recalculates the whole file when it opens it.
  
  Sheets can be as tall as Excel's, 1,048,576 rows: `DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet` was 1,000,000, so a store refused an Excel sheet filled to its last row. A formula can read 4,194,304 range cells, four whole columns at that height, where it gave `#NUM!` past 1,000,000; `=SUM(A:A)` on a sheet of 1,048,576 rows returned `#NUM!` before. XLSX import and export accept 4,194,304 cells by default (`maxCells` was 1,000,000), with 256 MiB per ZIP entry and 512 MiB in total (64 and 256 MiB before), and a snapshot can hold 512 MiB of JSON (64 MiB before), so such a workbook also loads in a store. `maxXmlElements` now counts the elements held at once: a worksheet's rows are released as they are read, so a sheet of more than about 700,000 cells no longer fails on it. Importing 4,194,304 numbers and loading them in a store peaks at about 1.6 GB of memory.

- [#1686](https://github.com/chh-ay/sheetwrite/pull/1686) [`6a347ef`](https://github.com/chh-ay/sheetwrite/commit/6a347ef96478d990177c30db762647f6be2c9c08) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export marks the formulas that Excel calculates every time it calculates as Excel saves them, `ca="1"`, with `aca="1"` too on a dynamic array: volatile formulas (`NOW`, `TODAY`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`, `CELL` and `INFO`, nested too), circular references, blocked spills, and every formula that reads one of them. The engine finds them in one walk of the dependency graph.

- [#1998](https://github.com/chh-ay/sheetwrite/pull/1998) [`de37602`](https://github.com/chh-ay/sheetwrite/commit/de37602e44b1df0f61ac08d4b358ad07cdfd751d) Thanks [@chh-ay](https://github.com/chh-ay)! - The XLSX package no longer loads the whole grid package, so converting files on a server starts faster.

- [#1617](https://github.com/chh-ay/sheetwrite/pull/1617) [`94f3f2c`](https://github.com/chh-ay/sheetwrite/commit/94f3f2c9a8facbc335e1966e2275d224308bb0eb) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export reads each formula once: the new engine export `exportXlsxFormulas` and its helper `formulasForXlsxExport(engine, formulas)` return the XLSX spelling and the dynamic-array formulas together, and core's `XlsxFormulaEngine` has the matching `exportFormulas(formulas)`. Export no longer calls `convertXlsxFormulas` and `xlsxArrayFormulas` on the same formulas.

- [#1548](https://github.com/chh-ay/sheetwrite/pull/1548) [`dac14ac`](https://github.com/chh-ay/sheetwrite/commit/dac14acad866a7304de5643ef59276f78b6f4687) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid draws Excel's Double, Single Accounting and Double Accounting underlines, diagonal borders, pattern fills and Fill Effects gradients. A pattern is Excel's 8-pixel tile in its pattern color over the cell color; a linear gradient runs at its angle and a path gradient spreads from its inner rectangle to the cell's edges. The cell editor shows a double underline as double.

- [#1685](https://github.com/chh-ay/sheetwrite/pull/1685) [`070cc77`](https://github.com/chh-ay/sheetwrite/commit/070cc77ce9b44f2f759402a5198d664580c64962) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes `#SPILL!`, `#CALC!` and `#GETTING_DATA` as Excel 365 saves them, so Excel opens the file without repairing it. A typed or calculated `#SPILL!` or `#CALC!` is written as `#VALUE!` with a rich value that holds the error, and for a formula, why it shows it: the size a blocked spill would cover and whether a merge, a table or the sheet's edge blocks it, why a `#CALC!` has no result, or that the error came from another cell. A typed `#GETTING_DATA` is written as `#N/A`. An error that a spill shows in the cells it covers is written as an error, not as text. The `xl/metadata.xml` part is built for each file, with dynamic arrays first and rich values second, as Excel writes it. Import reads Excel's rich `#SPILL!` and `#CALC!` back as those errors.

- [#1660](https://github.com/chh-ay/sheetwrite/pull/1660) [`5a8d12e`](https://github.com/chh-ay/sheetwrite/commit/5a8d12ee757f6f5e226f6712fdd71e2f2a0226ca) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX export now records a PivotTable's real location: the range of the report body written as its cells, and where its first header row, first data row and first data column are. Before, Excel saw a one-cell PivotTable with cells written beside it. The export also sets Excel 2010's option that leaves out the row of the Values field's own label, which matches how Sheetwrite lays out the output. It also records the pivot as created and updated in the current Excel version, as Excel saves a pivot it builds. Before, Excel opened the pivot as an Excel 2007 PivotTable and silently dropped its slicers and timelines. Each worksheet pivot's export now carries the output's `headerRows` and `labelCols`.

- [#1810](https://github.com/chh-ay/sheetwrite/pull/1810) [`f55a7be`](https://github.com/chh-ay/sheetwrite/commit/f55a7be79c3dfe90a824f6f166b86fb60b295583) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving a grid or a store as XLSX validates the workbook faster. Core builds that snapshot itself from the store, every part a fresh copy, so the XLSX writer now checks it with direct reads, as the reader checks the workbook it built, instead of proving each field of each cell a plain data property. The size limit, the type checks and the errors are the same, and a snapshot your code passes to `toXlsxWorkbook` still gets the full check. On a workbook of a million cells (100,000 rows by 10 columns, 200,000 formulas), a save from a store took 1,686 ms instead of 2,224 ms in Bun and 2,044 ms instead of 2,200 ms in Node (medians of 7); in Chromium the difference was within the noise of the run.
- Updated dependencies: @sheetwrite/wasm@0.8.0

## 0.7.4

### Patch Changes

- [#1433](https://github.com/chh-ay/sheetwrite/pull/1433) [`4e945a9`](https://github.com/chh-ay/sheetwrite/commit/4e945a9dd0e7f54a44f09ab627ff87e0cd4b37a3) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › Chart splits the selection as Excel does. Leading columns of dates or text give the categories (one level each), and each numeric column is a series named by its header, so a Date column no longer becomes Series 1. A blank top-left cell makes the first row and column labels, and with as many or more columns than rows of values each row is a series. The Chart panel shows the same split.

- [#1441](https://github.com/chh-ay/sheetwrite/pull/1441) [`ff70e1f`](https://github.com/chh-ay/sheetwrite/commit/ff70e1fa42cd108f26788020cea240b5be76eeae) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › Chart builds the chart from every range of a multi-range selection, as Excel does. Ranges with the same rows are one table, their columns in selection order, so selecting Date, Units and Revenue apart gives Date as the categories and Units and Revenue as two series named by their headers; ranges with the same columns join by rows. Ranges that do not line up give their series one range after another. Before, only the first range was charted. A new chart also always shows where it is inserted: it goes beside the selection when it fits there in view, and otherwise moves inside the cells in view (next to the Chart panel), clear of the active cell where it can, instead of landing off screen. Where the cells in view are smaller than the chart, as on a phone, it shrinks to fit them at the same proportions, down to 160 px wide. Charts now sit above the cells and their selection, highlights and copy marquee, as in Excel, so the selection no longer paints over a chart; the cell editor, the fill tip, Auto Fill Options and a cell's input message still show above charts.

- [#1442](https://github.com/chh-ay/sheetwrite/pull/1442) [`eea8ffd`](https://github.com/chh-ay/sheetwrite/commit/eea8ffd8b23bbb9f3e1ca80b3a0b8d397eeae99a) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › Chart on a phone, where a panel covers the grid, no longer opens the Chart panel over the new chart: the chart shows, selected, and its menu's Edit chart opens the panel. On a desktop the panel still docks beside the grid. A new chart now also stays inside the browser window when the grid runs past it, and a pixel clear of the docked Chart panel, so its legend is no longer below the fold and its right edge no longer under the panel.

- [#1430](https://github.com/chh-ay/sheetwrite/pull/1430) [`0de3d53`](https://github.com/chh-ay/sheetwrite/commit/0de3d536990d35d5b775e0ed9208529e74aec53a) Thanks [@chh-ay](https://github.com/chh-ay)! - Dashboard slicers keep their values on Clear's line and wrap them beneath it, and a slicer item grows to fit its values, so no value is cut off in a narrow slicer or on a phone. Dashboard item menus and panel menus show the chevron that ribbon and menu arrows use, in place of the solid ▾.

- [#1435](https://github.com/chh-ay/sheetwrite/pull/1435) [`ab9cc8e`](https://github.com/chh-ay/sheetwrite/commit/ab9cc8e698af504ccb542581558df5f544f03aa9) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells opens its Font and Border colour pickers under the Color box and inside the dialog, scrolling the dialog to show them, so they no longer cover the title and tabs; on a phone the palette sits in the dialog under the Color box. More Colors…'s colour box is a whole touch target on a touch screen. Fill shows its Sample beside the palette, so the dialog's tabs share a shorter height, and Data Validation spaces its rows as Format Cells does.

- [#1437](https://github.com/chh-ay/sheetwrite/pull/1437) [`d9b882a`](https://github.com/chh-ay/sheetwrite/commit/d9b882af88ca8250a489a3705df297c78d5888b7) Thanks [@chh-ay](https://github.com/chh-ay)! - As in Excel, no gridline is drawn through text that spills into empty cells beside it, so a long label reads as one run. When the sheet tabs overflow, no part of an inactive tab shows beside the leading scroll arrow: the arrow covers what it leaves of the tab it cuts. An active tab wider than the strip still shows its end and its ⋯ button.

- [#1434](https://github.com/chh-ay/sheetwrite/pull/1434) [`b496a25`](https://github.com/chh-ay/sheetwrite/commit/b496a253f2eb498f8cf25e69c6f8c98529c4f2ed) Thanks [@chh-ay](https://github.com/chh-ay)! - The name box works with defined names as Excel's does: a defined name selects the range it refers to, a table name selects the table's data rows, and a new valid name is defined for the selection as one undo step. Text it can't use shows "Reference isn't valid." in an alert that screen readers announce, as in Excel, and after OK the name box keeps the keys with your text selected. The Keyboard shortcuts panel shows "No command matches…" centred in the table's place, not at the top of an empty panel.

- [#1440](https://github.com/chh-ay/sheetwrite/pull/1440) [`9ae39a6`](https://github.com/chh-ay/sheetwrite/commit/9ae39a6a37b8fd63fde86a94329e95679165d1ba) Thanks [@chh-ay](https://github.com/chh-ay)! - The name box takes a union of references, such as `A1:A12,E1:E12,G1:G12`, and selects each range as one multi-range selection whose first cell is the active cell, as Excel does; on a phone this is how to select several ranges. It shows the defined name that refers to exactly the selected range, a name scoped to the sheet first, in place of the top-left cell's address, also after going to or defining the name. With a mouse the name box is wider, so it fits a name of about 11 characters as Excel's does; a longer name ends in an ellipsis and shows whole in its tooltip.

- [#1439](https://github.com/chh-ay/sheetwrite/pull/1439) [`7906d7f`](https://github.com/chh-ay/sheetwrite/commit/7906d7f68bd6f8d77a298f4143a90fd2c7e0acb7) Thanks [@chh-ay](https://github.com/chh-ay)! - A remote selection's name no longer covers cell text. As in Excel, the selection carries a small flag in the collaborator's color on its top border, at its right end, never over the column headers. The flag shows the collaborator's full name for two seconds when they arrive or move and when your active cell enters their selection, and while the mouse points at their cells.
- Updated dependencies: @sheetwrite/wasm@0.7.4

## 0.7.3

### Patch Changes

- [#1411](https://github.com/chh-ay/sheetwrite/pull/1411) [`0dcc98d`](https://github.com/chh-ay/sheetwrite/commit/0dcc98dc83583fb964642113d8c6e8ae9e74d0ee) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting a range whose merged cells are not all the same size now says "To do this, all the merged cells need to be the same size." in an alert, as Excel does, instead of doing nothing. Deleting a sheet that holds data asks "Sheetwrite will permanently delete this sheet. Do you want to continue?" (Delete or Cancel) first; an empty sheet is still deleted at once. Move or Copy opens in the shared modal dialog, with a "Before sheet:" list in the dialog's font and "Create a copy". The Keyboard shortcuts panel shows one line ("No command matches …") instead of an empty table when nothing matches, and the AutoFilter value list is only as tall as its rows, up to nine, and scrolls beyond them. Dialogs are centred in the window again on a page with a classic scroll bar or a reserved scroll bar gutter; they sat half its width to one side. The Sort panel's buttons are Excel's "Add Level" and "Delete Level".

- [#1424](https://github.com/chh-ay/sheetwrite/pull/1424) [`560030f`](https://github.com/chh-ay/sheetwrite/commit/560030f9b1d3ed51b62e09356ba3f022b23cda2a) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells is easier to use on a phone. On a touch screen under 600 px wide, the Fill palette turns so every swatch is a full 44 px target: each theme colour is a row with its shades across it, and the standard colours follow in rows as wide; the arrow keys move between swatches as they are shown. The Border tab is laid out as Excel's: Line style and Color on the left, and the Presets right over the preview and its border buttons on the right; on a phone it is one column in that order, and the whole tab scrolls into reach. On a phone the dialog fills the screen and scrolls, so each tab is only as tall as its own content; on a wide screen every tab keeps the tallest one's height, so switching tabs does not move the buttons.

- [#1412](https://github.com/chh-ay/sheetwrite/pull/1412) [`567ed7a`](https://github.com/chh-ay/sheetwrite/commit/567ed7a0a00e57b621cf44ecade0bbb558fcd769) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells' Alignment, Font, Border and Fill tabs no longer spread their settings down the dialog: every tab keeps its rows at the top. The four tabs now follow Excel's layout. Alignment groups its settings under Text alignment and Text control. Font has Excel's Font, Font style and Size lists, an Underline box, a Color button that opens the palette (with Automatic in it), Effects and a Preview. Border has the None, Outline and Inside presets, a line button for each edge and for the lines between cells around a preview, and a line Style and Color. Fill shows the theme and standard colours, No Color, More Colors… and a Sample. Choosing a category, font, style or colour now previews on the selected cells at once. The command icon sheet gains three glyphs: `borderInside`, `borderInsideHorizontal` and `borderInsideVertical`.

- [#1422](https://github.com/chh-ay/sheetwrite/pull/1422) [`054fddf`](https://github.com/chh-ay/sheetwrite/commit/054fddf4b94da7686ebb25016c516d992e6a638f) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula assist no longer loses a suggestion when you type before it has finished loading. A formula typed while the predictor was still loading showed nothing until the next key; it now shows its suggestion when the predictor arrives. An edit that started while the add-on was still counting the workbook's formulas could get no suggestion at all, because the formulas counted so far outweighed the neighboring cells; the workbook's formulas now propose nothing until the count is done. A suggester whose answer changes without a key calls the new `FormulaEdit.refresh()`, and the formula bar asks `suggest` again.

- [#1404](https://github.com/chh-ay/sheetwrite/pull/1404) [`fd7c5bf`](https://github.com/chh-ay/sheetwrite/commit/fd7c5bf09fb682ca447ddf1bed4305efcbe8e020) Thanks [@chh-ay](https://github.com/chh-ay)! - The name box and formula bar keep their one-line size when mounted outside the shell (a regression in 0.7.2).

- [#1402](https://github.com/chh-ay/sheetwrite/pull/1402) [`d40ea32`](https://github.com/chh-ay/sheetwrite/commit/d40ea32e52add8057b7ca7278a0456b28bed195b) Thanks [@chh-ay](https://github.com/chh-ay)! - Every command in the sheet tab menu, the ribbon's menus and the AutoFilter dropdown now has its own glyph, so no label jumps left or right. The command icon sheet gains `renameSheet`, `hideSheet`, `unhideSheet` and `deleteSheet` (the sheet tab menu and its Unhide button), `insertColumns` and `deleteColumns` (Insert Columns Left and Right, Delete Sheet Columns), `autoFitRowHeight` and `autoFitColumnWidth`, `freezeTopRow`, `freezeFirstColumn` and `unfreezePanes` (Freeze Panes' options), `clearContents` and `deleteNote`; the context menu's column, AutoFit, Clear Contents and Delete Note rows use them too. The AutoFilter dropdown's sort and Clear Filter rows show `sortAsc`, `sortDesc` and `clearFilter`, and `config.icons` overrides apply there.
  
  Menu commands take Excel's names. The sheet tab menu's Remove is now Delete (its accessible name "Delete <sheet> sheet") and Tab Color… is Tab Color. The context menu says Clear Contents, Format Cells…, Pick From Drop-down List…, New Note, Edit Note, Delete Note, Merge Cells, Unmerge Cells, Row Above, Row Below, Column Left, Column Right, Unhide, AutoFit Row Height, AutoFit Column Width, Filter by Selected Cell's Value, Reapply, Clear Filter and Show Field List (it was PivotTable Fields), and its built-in actions' default labels are title-cased to match (Delete Sheet Rows, Hide Rows, Unhide Columns, Sort View A to Z and so on). The ribbon's Delete menu says Delete Sheet Rows and Delete Sheet Columns.
  
  The sheet tab menu and the Unhide list now use the menu ink, surface and line instead of the tab bar's tab text colour, which a grid takes from its theme's `headerFg` and so showed every row in the accent colour in themes whose header text is the accent.

- [#1417](https://github.com/chh-ay/sheetwrite/pull/1417) [`b396039`](https://github.com/chh-ay/sheetwrite/commit/b396039ebf95f3d7b86d1eb4bc9ce67e7398be23) Thanks [@chh-ay](https://github.com/chh-ay)! - The name box and `goToCell` accept any column up to XFD, as Excel does. A column past the sheet's own was refused when the grid was too narrow to draw it, as on a phone. The grid now widens to reach that column.

- [#1414](https://github.com/chh-ay/sheetwrite/pull/1414) [`bcc6167`](https://github.com/chh-ay/sheetwrite/commit/bcc61676e9b36d315121d7707efe7fd953b6b355) Thanks [@chh-ay](https://github.com/chh-ay)! - Phones get a usable ribbon, find bar, sheet tabs, status bar and AutoFilter dropdown.
  
  - The ribbon's More popup stays inside the screen. It wraps its rows and scrolls, so Font Color and every other command can be reached.
  - On a narrow grid, the find bar stacks into two rows. The search field takes the full width, with the match count inside it. The replace field goes under it when shown, and all the buttons sit in one row below.
  - The sheet tab scroll arrows no longer draw over a tab's label.
  - The status bar's selection summary keeps padding from the edge, ends in an ellipsis when it is cut, and shows the whole line as a tooltip.
  - The AutoFilter dropdown fits the screen, with OK and Cancel in view.
  - On touch screens, dialog tabs, selects, text fields and the in-cell editor are at least 44 px tall.
  - On desktop, ribbon split arrows are at least 24 px wide, and the font, size and number format boxes are at least 24 px tall.

- [#1423](https://github.com/chh-ay/sheetwrite/pull/1423) [`fb7e38e`](https://github.com/chh-ay/sheetwrite/commit/fb7e38e2a182662c05d7c619b8057b8afb9fb25c) Thanks [@chh-ay](https://github.com/chh-ay)! - Context submenus and the sheet tab menus fit phones.
  
  - On a phone-width or touch screen, a context menu submenu (Insert, Delete, Row, Column, Filter, Merge) opens in the menu's place under a **‹ Back** row, instead of flying out over the rows it opened from. Left and Escape still go back. Desktops keep the fly-out submenus.
  - The sheet tab menu and its Tab Color palette stay under the ⋯ button and inside the screen, and scroll on a short one. The palette is only as wide as its swatches, and on a touch screen each swatch is a 44 px target.

- [#1401](https://github.com/chh-ay/sheetwrite/pull/1401) [`3d2c3e1`](https://github.com/chh-ay/sheetwrite/commit/3d2c3e19b8e70347706089a7487dc1829198247d) Thanks [@chh-ay](https://github.com/chh-ay)! - Doc comments now call Keyboard shortcuts a dialog, list every ribbon tab, describe `ValidationPolicy`, `ChartRange`, `ChartSeries`, `ChartView` and `Theme.accent` in plain words, and add the stylesheet import to the React examples.

- [#1419](https://github.com/chh-ay/sheetwrite/pull/1419) [`4b1b5b9`](https://github.com/chh-ay/sheetwrite/commit/4b1b5b9e1108ae3ee5b33be931ecab8487bf8510) Thanks [@chh-ay](https://github.com/chh-ay)! - On a narrow grid, the active sheet tab's ⋯ options button is no longer hidden under the tab scroll arrows, so a tap on it opens the sheet menu. When the tabs start to overflow, the strip scrolls the active tab back into view; an active tab wider than the strip shows its end, where the ⋯ button is. The sheet menu also opens at its button's final place instead of moving when the arrows appear.
- Updated dependencies: @sheetwrite/wasm@0.7.3

## 0.7.2

### Patch Changes

- [#1393](https://github.com/chh-ay/sheetwrite/pull/1393) [`537d536`](https://github.com/chh-ay/sheetwrite/commit/537d536f8ca5a5a02639365f5eddc08e5d08043c) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon, the toolbar, the formula bar, the name box, the sheet tabs and the status bar are built on the shared control primitives. Their buttons, split buttons, font and number format boxes, zoom stepper, tabs, menus and fields take their size, radius, gap and colours from the tokens. Icons are sized to the line of text and pulled out to sit concentric at a button's edge, and labels are pushed in by the corner's curve. So `--sheetwrite-py`, `--sheetwrite-px`, `--sheetwrite-font-size` and `--sheetwrite-radius-policy` now reach every chrome control. The ribbon, toolbar and tab bar are dense (24 px controls, 44 px on touch screens). Their heights come from the stylesheet, and the grid and the shell read them back instead of fixed pixel values. The sheet tab bar's text is the widget font one step up the type scale, and its hover and selected colours are derived from `--sheetwrite-tab-bg`, `--sheetwrite-tab-fg`, `--sheetwrite-tab-border` and `--sheetwrite-tab-active-fg`. `--sheetwrite-tab-font`, `--sheetwrite-tab-hover-bg` and `--sheetwrite-tab-active-bg` are deprecated: they still override when a host sets them, and are removed in 0.8.0. The `.sheetwrite-ribbon-icon`, `.sheetwrite-ribbon-label`, `.sheetwrite-ribbon-caret`, `.sheetwrite-command-toolbar-separator`, `.sheetwrite-tab-icon` and `.sheetwrite-tab-menu-icon` classes are replaced by `.sheetwrite-icon-slot`, `.sheetwrite-label`, `.sheetwrite-chevron` and `.sheetwrite-separator`. Command icons default to the line height instead of 16 px.

- [#1391](https://github.com/chh-ay/sheetwrite/pull/1391) [`e5dcec9`](https://github.com/chh-ay/sheetwrite/commit/e5dcec90d1265f5377fa44896199c620a8a8ae4d) Thanks [@chh-ay](https://github.com/chh-ay)! - The find and replace bar is laid out again on the shared control primitives. The search field shows its match count inside, and Previous, Next, Find all, Replace, Options and Close are icon buttons with tooltips. Replace and Options are toggles. The replace field lines up with the search field and stays hidden until Ctrl/Cmd+H or the Replace toggle shows it. Options are aligned label and select pairs. Find all results are a table with a sticky header, and they drop the Formula column when no match has a formula. The icon sheet gains the `findPrevious`, `findNext`, `findAll`, `replace` and `close` glyphs, which `config.icons` can override.
  
  The dashboard, chart frames, cell notes, input messages and the status notice also use the primitives and CSS tokens, so they follow `--sheetwrite-py`, `--sheetwrite-px`, the font size and the radius policy along with every other control. A selected chart now marks itself with `data-selected` instead of the `sheetwrite-object-selected` class, and a slicer value no row has is marked `data-empty` instead of `data-no-data`.

- [#1385](https://github.com/chh-ay/sheetwrite/pull/1385) [`5a58dc1`](https://github.com/chh-ay/sheetwrite/commit/5a58dc1229379bf908b512fd19eb651a846d8082) Thanks [@chh-ay](https://github.com/chh-ay)! - The stylesheet now takes its sizes and colours from a few inputs in the new `styles/tokens.css`: `--sheetwrite-py` and `--sheetwrite-px` (density), `--sheetwrite-font-size` and `--sheetwrite-type-ratio`, `--sheetwrite-radius-policy`, the pointer targets, and the surface, ink, accent, line, danger, warning and success colours. Spacing, control heights, radii, focus rings, hover, pressed and selected colours, shadows, layers and motion are derived from them, so setting one input on the grid or a widget changes every control it reaches. The new `styles/primitives.css` defines the shared controls, surfaces and rows the widgets are moving onto. `grid.css` imports both, so imports stay the same. The chart series colours moved from `charts.css` to `tokens.css`. The notes, the input message, the action status, the fill tip and the data validation list now use the scale: their padding, radius and shadow move by up to a few pixels.
  
  `Theme` has a new `accent` field (CSS: `--sheetwrite-accent`) for the chrome's accents: primary buttons, checked boxes, pressed toggles, focus rings and the active ribbon tab. It defaults to Sheetwrite green, `#00744f` (`#3edc9b` in the stylesheet's dark variant). These accents used `headerFg` before, so a host that sets `headerFg` but no `accent` now gets the green accents; set `accent` to keep the old colour. Header text still uses `headerFg`. Text on the accent is the theme's `bg` or `fg`, whichever contrasts more with it, so a dark theme that keeps the light-theme accent still has readable primary buttons.

- [#1386](https://github.com/chh-ay/sheetwrite/pull/1386) [`5ab4b81`](https://github.com/chh-ay/sheetwrite/commit/5ab4b81e250ec15560838e2579b4d658b4ded460) Thanks [@chh-ay](https://github.com/chh-ay)! - Dialogs share one modal layout in both themes: a scrim that dims the page, a header with the title and a close button, a body that scrolls, and a row of buttons with one primary action. Controls are 32 px tall, 44 px on touch screens. The Keyboard shortcuts dialog is redesigned: its table fills the dialog under a sticky header, each row sits on one centre line, each binding is one chip whose remove button shows on hover or focus, Add keys is a quiet text button, and on a phone the dialog fills the screen with each command stacked.

- [#1389](https://github.com/chh-ay/sheetwrite/pull/1389) [`c968724`](https://github.com/chh-ay/sheetwrite/commit/c968724068edd370dab95a8fc65d155eae3d7778) Thanks [@chh-ay](https://github.com/chh-ay)! - Move every dialog onto the shared dialog layout. Format Cells, Data Validation, Paste Special, the Insert and Delete choices, the merge warning and the data-validation error alert now use the same fields, tabs, lists, choice rows and button rows at the 32 px (44 px on touch) target in both themes, and the side panels' controls use the same control styles. Format Cells' Number tab is laid out as Excel's: the Category list (now with Special: Zip Code, Zip Code + 4, Phone Number and Social Security Number) beside a read-only Sample and the category's settings, with Date and Time types listed as the cell's value in each format, negative-number choices in the chosen format, and a message when OK is refused for an empty custom code. Its tabs share one height, so switching tabs doesn't jump. The merge warning lists the values it would discard, one per line, with a Merge button. When a rule has no message of its own, the error alert shows Excel's default text, then what the rule allows, with its bounds in the cell's number format.

- [#1387](https://github.com/chh-ay/sheetwrite/pull/1387) [`11bc305`](https://github.com/chh-ay/sheetwrite/commit/11bc30509f4a641b73b224dc76b8df11e6f59dca) Thanks [@chh-ay](https://github.com/chh-ay)! - Call the engine directly with plain values. `setSparseCells`, `setBlockCells` and `setColumnBlockCells` write cells with one string per cell, as `setSparseBlock` took them in 0.6, and `formulasToXlsx`, `formulasFromXlsx` and `arrayFormulaIndices` take a list of formulas and return every formula in input order. They build the UTF-8 buffers, offsets and UTF-16 ends that the raw `CellStore` methods and formula functions take; the raw calls stay as the low-level transport, and `packTexts` builds their text buffer. Core builds its block text and XLSX formula batches with the same functions.

- [#1388](https://github.com/chh-ay/sheetwrite/pull/1388) [`a15f59c`](https://github.com/chh-ay/sheetwrite/commit/a15f59c52701816fe6bf77764d08c53b2b484421) Thanks [@chh-ay](https://github.com/chh-ay)! - Report loading changes and show placeholders in dense mode. The new `loading-change` grid event, `{ sheet, waiting }`, fires when the rows the grid shows start or stop waiting on `getRows`; React forwards it as `onLoadingChange`, Vue as `@loading-change` and Svelte as `onLoadingChange`. In dense datasource storage, an empty cell whose rows have not arrived now paints the same static loading bar as paged storage and reads as "Loading" to screen readers; `getCell`, copy and export still return it as empty.

- [#1398](https://github.com/chh-ay/sheetwrite/pull/1398) [`125dcef`](https://github.com/chh-ay/sheetwrite/commit/125dceff52c7b1f030117b6666696211053a70f8) Thanks [@chh-ay](https://github.com/chh-ay)! - The context menu, the AutoFilter dropdown, the ribbon and toolbar menus, colour palettes and forms, the data validation and Pick From Drop-down lists, formula help and the fill tip are now built from the shared menu, row, control, popover and tooltip primitives. Their row height, padding, radius, hover and focus ring follow the token inputs (`--sheetwrite-py`, `--sheetwrite-px`, `--sheetwrite-radius-policy`, the colours) instead of fixed pixels, and the nested shapes are concentric: a row's radius is its menu's less the menu's inset. Menus use dense rows (24 px minimum, 44 px on touch), so a row is about one pixel taller than before. The documented context menu hooks (`.sheetwrite-context-menu-item`, `-item-disabled`, `-shortcut`, `-sep`) stay; formula help no longer reads `--sheetwrite-assist-*`: set `--sheetwrite-surface`, `--sheetwrite-ink` and `--sheetwrite-line` on it instead.

- [#1392](https://github.com/chh-ay/sheetwrite/pull/1392) [`6853a49`](https://github.com/chh-ay/sheetwrite/commit/6853a49213584cf2171deb36ee98db43123365c1) Thanks [@chh-ay](https://github.com/chh-ay)! - Cover slow devices from the first byte to the first frame. The adapters' `fallback` now stays over the host until the grid's first frame is painted, including a worker renderer's first frame, and then fades out (at once under `prefers-reduced-motion`), so a slow device never shows an empty box between the engine loading and the grid painting. Without a `fallback`, the adapters show a built-in skeleton: static DOM and CSS with the column header bar, the row header strip, faint grid lines at the grid's own sizes, and the toolbar and sheet tab bands when they are on; `skeleton={false}` turns it off. A vanilla page calls `renderGridSkeleton(host, options)` before `initSheetwrite`, and `createGrid` removes the skeleton after its first frame. An opt-in shimmer is CSS only (`--sheetwrite-skeleton-shimmer: sheetwrite-shimmer`). A chart shows a static chart shape until the charts chunk draws it, a lazily loaded panel shows a skeleton body until its code arrives, and opening a large workbook shows a quiet "Opening workbook…" status while the host is `aria-busy`.

- [#1384](https://github.com/chh-ay/sheetwrite/pull/1384) [`e7fb5ff`](https://github.com/chh-ay/sheetwrite/commit/e7fb5ff6985cf0c3a934d859ddbaa94a7d1a70b0) Thanks [@chh-ay](https://github.com/chh-ay)! - Show loading states without animating the canvas. A cell whose page has not loaded in paged datasource storage, and a formula that reads one, now paints a static bar in the new `--sheetwrite-skeleton` colour (the text colour at 12 % over the cell) instead of the `#LOADING!` text; `getCell`, copy and export still return `#LOADING!`. The grid's `role="grid"` element carries `aria-busy="true"` while the rows it shows wait on `getRows`, and reads a loading cell as "Loading". The React, Vue and Svelte hosts carry `aria-busy="true"` while the WASM runtime initializes.
- Updated dependencies: @sheetwrite/wasm@0.7.2

## 0.7.1

### Patch Changes

- [#1370](https://github.com/chh-ay/sheetwrite/pull/1370) [`2f1ff31`](https://github.com/chh-ay/sheetwrite/commit/2f1ff3112a0cb9ff3b80657d988bc8b45702c521) Thanks [@chh-ay](https://github.com/chh-ay)! - Make the side panels readable and plain. Version History lays out its versions, restore options and changes in titled sections with cards, names changed sheet settings in words ("frozen columns", "sort", "conditional formatting") instead of property names, and shows values in the cell's number format, or with the locale's grouping (45,000 → 39,100). Queries & Connections, Data Model, Measures, Name Manager, Edit Links, Sort, Insert KPI Card and Insert Slicers use the same sections, cards and button rows, and their messages no longer mention engines, callbacks or XLSX parts.

- [#1371](https://github.com/chh-ay/sheetwrite/pull/1371) [`931c58e`](https://github.com/chh-ay/sheetwrite/commit/931c58e7ae1040afc51310cc29595e88670ef702) Thanks [@chh-ay](https://github.com/chh-ay)! - The side panels share one layout in both themes: a header, sections with titles, labels above their controls, button rows, and lists of cards with subtle borders, all with even spacing. Controls are 32 px tall, 44 px on touch screens. The body scrolls without cutting off a control at its edge, and long text wraps. Drag the panel's inner edge, or focus it and press the arrow keys, Home or End, to resize the panel between 280 and 720 px; the grid keeps the width for every panel it opens. On a grid narrower than 600 px, such as on a phone, a panel covers the whole grid instead. The name box and the formula bar are 32 px tall, 44 px on touch screens.
- Updated dependencies: @sheetwrite/wasm@0.7.1

## 0.7.0

### Minor Changes

- [#622](https://github.com/chh-ay/sheetwrite/pull/622) [`5ddb4b4`](https://github.com/chh-ay/sheetwrite/commit/5ddb4b458a11733138ec0a8eb9b48f9522aeb400) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** the simple `Sheetwrite` component has one size rule in React, Vue and Svelte: give exactly one of `height` or `fill`.
  
  - All three check it the same way, while rendering and before a grid mounts. Both or neither throws `SheetwriteError` with code `invalid-argument` and operation `create-grid`. React used to accept both or neither at run time and let `fill` win. Svelte checked after the grid had mounted.
  - Vue types `fill` as `fill?: true`, like React and Svelte, and its `SheetwriteProps` is now a type alias whose `height` and `fill` exclude each other. Code that extends the `SheetwriteProps` interface must use the type instead, and TypeScript code that passes `fill: false` must leave `fill` out.
  - The Svelte `Sheetwrite` declaration keeps the `Row` and `Id` generics, so `columns`, `getRowId` and the row callbacks are typed from your `defaultRows`.

- [#466](https://github.com/chh-ay/sheetwrite/pull/466) [`2800304`](https://github.com/chh-ay/sheetwrite/commit/28003040e4c0eed510d19bf960f65021bb522239) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** add-ons install through one entry point, `initSheetwrite({ engine, source, addons })`.
  
  - Core exports one `SheetwriteAddon` type: a `name`, an optional `setup(context)` hook that gives core the add-on's page-wide parts, and an optional `grid({ grid, settings })` hook that runs for each new grid and may return a cleanup that runs when that grid is destroyed.
  - `initSheetwrite` takes one options object. `engine` selects the engine (the default engine otherwise), `source` gives explicit WASM bytes or a URL, and `addons` lists add-ons. Setup runs once per add-on, in list order, after the engine loads. A name listed twice in one call rejects with `invalid-argument` before any setup runs. A name installed by an earlier call is kept, so repeated calls, as framework adapters make, change nothing. The registry code loads only when a page installs an add-on.
  - `createGrid(host, { addons: { [name]: settings } })` and `createGridFromSnapshot` pass per-grid settings to an installed add-on. Settings for a name that `initSheetwrite` did not install reject with `invalid-argument` before the grid is built. A grid hook that throws destroys the grid.
  - Each add-on package exports one factory named `<name>Addon`, and each loads its heavy code on first use:
    - `chartsAddon()` from `@sheetwrite/charts`: the SVG drawing code loads when a grid is created.
    - `xlsxAddon()` from `@sheetwrite/xlsx`: the codec loads on the first XLSX call.
    - `functionsAddon([{ metadata, implementation }])` from `@sheetwrite/core/functions`: functions given at init apply to every grid; `addons: { functions: [...] }` adds functions to one grid and replaces init functions of the same name there. Functions register when a grid is created; there is no runtime add or remove.
    - `queriesAddon({ fetchSource })` from `@sheetwrite/queries`: each grid with a `fetchSource` gets a query session, which `querySessionOf(grid)` resolves to. The engine loads in the background when such a grid is created.
    - `historyAddon()` from `@sheetwrite/core/history`: a grid with `addons: { history: { archive, authorId } }` shows Version History and Save Version.
    - `externalLinksAddon({ resolve })` from `@sheetwrite/core/external-links`: gives each grid's Edit Links panel its Update Values resolver.
  - The React, Vue and Svelte grid components take an `addons` prop with the same per-grid settings. A change to it recreates the grid, like the other options that apply at creation.
  
  Removed: the `@sheetwrite/charts/register` entry; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: `registerChartsBackend()` from `@sheetwrite/charts`; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: the `@sheetwrite/xlsx/register` entry; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `registerXlsxBackends()` from `@sheetwrite/xlsx`; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `setChartRendererFactory` and `setChartViewProviderFactory` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.charts({ views, renderer })` instead.
  Removed: `setXlsxWorkbookBackend`, `setXlsxTableImportBackend` and `setXlsxTableExportBackend` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.xlsx({ workbook, tableImport, tableExport })` instead.
  Removed: the positional arguments of `initSheetwrite(source, engine)`; use `initSheetwrite({ source, engine })` instead.
  Removed: `registerFunction` from `@sheetwrite/core/functions`; use `functionsAddon([...])` at init or `createGrid(host, { addons: { functions: [...] } })` instead.
  Removed: `unregisterFunction` from `@sheetwrite/core/functions`; use a grid created without the function instead.
  Removed: `createQuerySession` from `@sheetwrite/queries`; use `queriesAddon({ fetchSource })` and `querySessionOf(grid)` instead.
  Removed: `registerQueryCommands` from `@sheetwrite/core`; use an add-on whose `grid` hook calls `context.queryCommands(commands)` instead.
  Removed: `createHistoryCommands` from `@sheetwrite/core/history` and `GridConfig.history`; use `historyAddon()` and `createGrid(host, { addons: { history: { archive, authorId } } })` instead.
  Removed: `HistoryCommandsOptions` from `@sheetwrite/core/history`; use `HistoryAddonOptions` instead.
  Removed: `connectExternalLinks` from `@sheetwrite/core/external-links`; use `externalLinksAddon({ resolve })` instead.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - When two or more entries in the column begin the typed text, AutoComplete lists them under the cell editor. Inline completion and its keys stay as in Excel; Alt+Down moves into the list, the arrow keys move, and Enter or a click puts the entry in the cell.

- [#877](https://github.com/chh-ay/sheetwrite/pull/877) [`d2c286f`](https://github.com/chh-ay/sheetwrite/commit/d2c286f359eddd3ceae65c9f8ae80aaa8db65c92) Thanks [@chh-ay](https://github.com/chh-ay)! - The fill handle shows the value the last cell will get in a tip while it is dragged, and after a fill the Auto Fill Options button redoes it as Copy Cells, Fill Series, Fill Formatting Only or Fill Without Formatting (and Fill Days, Weekdays, Months or Years for dates), as one undo step, as in Excel. New glyph `autoFillOptions`.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter dropdown counts rows. Each value shows how many rows hold it ("North 12"), as do a date column's years, months and days, and OK counts the rows the choice keeps, live: "OK (12 of 48 rows)". The engine returns the counts with the distinct values, in the same scan. A column whose own filter is a value list no longer scans the column a second time to tick its values.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter treats a date column as Excel does. A number whose cell has a date format is a date, and a column of mostly dates offers Date Filters. The value list groups dates by year, month and day, and each value shows as its cell shows it (`$39.50`, not `39.5`). Before, only the column's own type and format counted.
  
  Date Filters adds Excel's periods: Tomorrow, Today, Yesterday, the next, this and last week, month, quarter and year, Year to Date, and All Dates in the Period. They are the new `ColumnFilter` kind `{ kind: "dynamic", type }`, typed `DynamicDateFilter`, with Excel's XLSX `dynamicFilter` names; `isDynamicDateFilter(name)` checks a name. XLSX import and export keep them, and export names a value list's numbers by their cells' text.

- [#736](https://github.com/chh-ay/sheetwrite/pull/736) [`2c06012`](https://github.com/chh-ay/sheetwrite/commit/2c0601238ee6b574f66bb10fab3e8a6515a2002b) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's AutoFilter, in the document model. `Grid.setAutoFilter(range)` turns filter buttons on for a range whose first row is the header, and `setAutoFilter(null)` turns them off; with an AutoFilter, column filters hide only the range's rows below the header, so the header, and rows above and below the range, always show. `getAutoFilter()` reads it and `reapplyFilter()` filters again after edits, as Excel's Reapply. The sheet's `autoFilter` saves with the snapshot, syncs to collaborators, follows inserted and deleted rows and columns, and is one undo step.
  
  A new column filter, `{ kind: "custom", join, conditions }`, holds Excel's custom AutoFilter: one or two conditions (equals, does not equal, greater or less than, begins with, ends with, contains, does not contain), joined by AND or OR. They match as COUNTIF criteria do, wildcards and blanks included.
  
  Column filters now keep through inserted and deleted rows, and move with their columns when columns are inserted, deleted or moved; before, any row or column edit cleared them.
  
  XLSX import reads a worksheet `<autoFilter>`, with value lists, custom filters and non-blank filters, instead of dropping it with a warning; rows the filter hid in Excel become filtered rows, not hidden ones. Export writes `<autoFilter>`, the `_xlnm._FilterDatabase` name and, when it comes from a grid or store, the rows the filter hides, so Excel opens the file filtered.

- [#743](https://github.com/chh-ay/sheetwrite/pull/743) [`4b5d9d2`](https://github.com/chh-ay/sheetwrite/commit/4b5d9d22f92abbab7acf55f95ed9f08f5d40bb1b) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's AutoFilter in the grid. Data › Filter, Ctrl+Shift+L and `grid.actions.toggleAutoFilter()` turn filter buttons on for the table, selected range or current region around the focus cell, and off again. Each header cell of the range shows a button, a funnel when its column is filtered. The button, or Alt+Down on the header cell, opens a dropdown: sort, Clear Filter From, Number, Text or Date Filters with Excel's Custom AutoFilter dialog, and a searchable value list with (Select All) and (Blanks). It lists the values of the rows the other columns' filters keep, as Excel does. The dropdown is a labelled dialog with a multi-select listbox, fully usable from the keyboard, and loads on first open.
  
  Data › Clear and Reapply, `clearFilters()`, `reapplyFilter()` and `filterBySelection()` join the ribbon, and a Filter submenu (filter by the selected cell's value, reapply, clear the column's filter) joins the cell context menu. Filtering keeps the selection on the header, and while a filter or hidden rows hide rows, row headers show the sheet's row numbers, as in Excel.

- [#320](https://github.com/chh-ay/sheetwrite/pull/320) [`5409cb5`](https://github.com/chh-ay/sheetwrite/commit/5409cb525b6a0946f890b2c4cf3b897512b3ce9f) Thanks [@chh-ay](https://github.com/chh-ay)! - **Behaviour change:** sync and collaboration coordinators treat an abort as cancellation, not as a failure.
  
  - Revision `list`, `preview` and `restore`, and comment `load`, `create`, `reply`, `resolve` and `mutate` accept a final optional `AbortSignal`. Cancelling, or destroying the coordinator, rejects the call with the signal's reason and emits no `error` event. A late response cannot create a preview grid or change the coordinator's version or threads.
  - Coordinator teardown and sync disconnection pass an `AbortError` reason to transport adapters, not a string.
  - A sync send aborted by `setOnline(false)` or `destroy()` rejects with that `AbortError` reason, not a `sync-failed` error, and emits no `error` event. The commit stays pending under its mutation ID.
  - Restoring durable pending commits stops after `destroy()`, and a storage abort caused by destroy is not reported as a hydration failure.
  - IndexedDB pending-commit storage keeps its typed `aborted` code.
  
  **Upgrade checklist:** do not compare cancellation reasons with the old string messages. Handle an `AbortError` rejection from comment `load`/`mutate` after `destroy()`, and from a sync send after `setOnline(false)`, as cancellation. Cancellation cannot undo a request the server already committed; keep mutation IDs to reconcile an ambiguous response.

- [#503](https://github.com/chh-ay/sheetwrite/pull/503) [`55bffb1`](https://github.com/chh-ay/sheetwrite/commit/55bffb17ed553f16f652aaed03f2cbd87b27970d) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts draw multi-level category labels, as Excel does ([#501](https://github.com/chh-ay/sheetwrite/issues/501)).
  
  - A category range of several rows and several columns holds one category level per column (per row when the values run along a row). The last column labels each point. `ChartSeriesView.categoryLevels` holds the outer levels, outermost first, each with `labels` and `formats`; a blank cell continues the group above it. `categories` stays the innermost level, so charts with one level do not change.
  - A chart over a pivot with more than one row field gets its outer row fields as outer levels. `categories` holds the leaf items, not the joined `East / Retail` label.
  - The renderer draws one row of labels per level: each outer label once, centered under its group, with lines between categories and groups. Crowded inner labels turn to read upward, and outer labels wrap. In bar charts the outer labels stand left of the inner labels and read upward.
  - `ChartDefinition.axes.multiLevelLabels: false` draws one row of labels, each the text of its levels from the outside in (Excel's Format Axis › Multi-level Category Labels, cleared). The Chart panel has a **Multi-level category labels** check box when the categories have levels.
  - XLSX writes category levels as `c:multiLvlStrRef` and reads them back; `c:noMultiLvlLbl` round trips. A chart over a pivot now reads the cells that hold the pivot's values, with the values as its cache: over a native worksheet PivotTable it is that table's PivotChart (`c:pivotSource`), and over a dashboard pivot item it reads the item's cells. Without such cells it keeps literal data; category levels then have the formula `#REF!` and the labels in their cache.

- [#803](https://github.com/chh-ay/sheetwrite/pull/803) [`d4bab01`](https://github.com/chh-ay/sheetwrite/commit/d4bab014eab6929e0c41e1948812298552520f51) Thanks [@chh-ay](https://github.com/chh-ay)! - Glyphs drawn for the 0.7.0 commands that showed a reused glyph or none:
  
  - **Insert Cells… and Delete Cells…** join Home › Cells › Insert and Delete (and Insert › Rows & Columns) and the context menu's Insert and Delete submenus, with the new `insertCells` and `deleteCells` glyphs. They open Excel's Insert or Delete dialog, as Ctrl/Cmd + + and Ctrl/Cmd + - do. New context-menu actions: `insertCells` and `deleteCells`.
  - **Format Cells…** joins Home › Cells › Format, and it and the context menu's Format cells… show the new `formatCells` glyph instead of the row-height glyph.
  - **AutoFilter header buttons** draw `filterArrow`, or `filterActive` (a funnel beside the arrow) on a filtered column, from the icon sheet, in its stroke and corners. Before, they were a filled triangle and a filled funnel, and the filtered button lost its arrow. They now need `icons.css`, which `styles.css` includes.
  - **Sort & Filter**'s glyph is the sort arrow beside a funnel, so the menu no longer shows the same glyph as its Filter item.
  - **PivotChart** shows the new `pivotChart` glyph (columns and the pivot's turning arrow) instead of Chart's glyph, which it sat beside.
  - **The sheet tab menu** shows `insertSheet`, `moveCopySheet` and `tabColor` beside Insert, Move or Copy… and Tab Color…, in an icon column like the context menu's. It needs `icons.css` for them, and `config.icons` overrides them. The tab bar's Add sheet plus is drawn at the icon sheet's stroke weight.
  - New on the icon sheet for commands that follow: `settings` and `keyboardShortcuts`.

- [#309](https://github.com/chh-ay/sheetwrite/pull/309) [`f8bce6b`](https://github.com/chh-ay/sheetwrite/commit/f8bce6bcea2f4bcedfacf38ec22ad64fc52fcd8a) Thanks [@chh-ay](https://github.com/chh-ay)! - Core failures have one shape. Bad host input and passed limits on public paths now throw a `SheetwriteError` with a code instead of a plain `Error`, `TypeError` or `RangeError`: simple columns, row bridge options and row IDs, `CellRenderer.dom()` results, store options, resource reports, restore blocks, transaction limits, datasource pages and unknown sheet IDs. `isSheetwriteError` checks the shape only, so it also accepts codes from a newer release. A failure stays small: its message and the strings in its `context` are cut to 8 KiB, a `context` over 1,024 entries becomes `{ truncated: true }` instead of making the constructor throw, and `SnapshotValidationError.errors` keeps the first 64 issues. `SyncProtocolError` keeps the original failure as its `cause`.
  
  Upgrade checklist:
  
  - If you catch `RangeError` or `TypeError` from `resolveTransactionResourceLimits`, `validateTransactionResources`, `createRowBridge`, `createSimpleGridInput`, `legacyFullWidthDataSource`, `decodeStoreMemoryStats`, `assertRuntimeResourceSnapshot` or a custom `CellRenderer`, check `isSheetwriteError(error)` and `error.code` instead. The new code is `invalid-argument`; the new operations are `store`, `transaction`, `render`, `row-bridge` and `resource-diagnostics`.
  - An unknown sheet ID throws `not-found` with operation `store` and `context.sheet`. Do not match the message.
  - A bad limit override throws `invalid-limits` everywhere, also from `IndexedDbPendingCommitStorage.load` (was `limit`) and direct workbook allocation (was `TypeError`).
  - The operation `comments` is now `comment`, and the grid export operation `export-xlsx` is now `xlsx-export`.
  - `datasource-error` contexts no longer copy column keys: they hold `columnBandCount` and the `start` and `end` of the first 64 bands. Read the keys from `event.request`.
  - If you `switch` over `SheetwriteErrorCode` or `SheetwriteErrorOperation` without a default case, add the new values.
  
  Changed: bad host input and passed limits on public paths throw a `SheetwriteError` (`invalid-argument`, `not-found`, `invalid-limits`) instead of `RangeError`, `TypeError` or `Error`; check `isSheetwriteError(error)` and `error.code` instead.
  
  Removed: the error operations `comments` and `export-xlsx`; use `comment` and `xlsx-export` instead.
  
  Changed: `datasource-error` contexts hold `columnBandCount` and the first 64 bands, not column keys; read the keys from `event.request` instead.

- [#321](https://github.com/chh-ay/sheetwrite/pull/321) [`b98d86b`](https://github.com/chh-ay/sheetwrite/commit/b98d86b61c767e0ba037723b9802ea855b2c8837) Thanks [@chh-ay](https://github.com/chh-ay)! - Synchronous sort, filter, hidden-row, row-group and view-clear methods now return the same `ApplyTransactionResult` as `applyTransaction`. Hosts can see when one of these calls is rejected or makes no change.
  
  Upgrade checklist:
  
  - `Grid.sortBy` and `Grid.sortByMulti` return `ApplyTransactionResult` instead of `void`.
  - `SheetwriteStore.sortBy`, `sortByMulti`, `setColumnFilter`, `filterBy`, `hideRows`, `showRows`, `groupRows`, `ungroupRows`, `setGroupCollapsed` and `clearView` return `ApplyTransactionResult` instead of `void`.
  - If your code implements these method types or assigns them to a callback type that returns `void`, update the declared return type.
  
  Changed: `store.setColumnFilter`, `filterBy`, `hideRows`, `showRows`, `groupRows`, `ungroupRows`, `setGroupCollapsed`, `clearView` and `grid.sortBy` return `ApplyTransactionResult` instead of `void`.

- [#414](https://github.com/chh-ay/sheetwrite/pull/414) [`94242d0`](https://github.com/chh-ay/sheetwrite/commit/94242d0eb3617f966a7df596bbfdb63c15349746) Thanks [@chh-ay](https://github.com/chh-ay)! - UI code uses one copy of each shared rule:
  
  - Double-clicking a column border fits the column to all of its rows with their cell fonts, as `grid.autoFitColumns` does, instead of only the rows on screen.
  - One cell style check guards hyperlinks, table styles and pasted Sheetwrite cells: font sizes from 1 to 409 points, as in Excel, and `#rrggbb` colors. A pasted style that breaks the check is dropped.
  - Anchored popups keep 8 px from the window edge, including the sheet tab menu.
  - With several ranges selected, the name box, formula bar, Explain Formula, link, note and PivotTable field commands use the top-left cell of the last range, where Excel keeps the active cell.
  
  Removed: `sanitizeHyperlinkStyle`; use `sanitizeCellStyle` instead.

- [#543](https://github.com/chh-ay/sheetwrite/pull/543) [`9a85f26`](https://github.com/chh-ay/sheetwrite/commit/9a85f26aecb57b42ff10f8f4702d2f833c5ea259) Thanks [@chh-ay](https://github.com/chh-ay)! - The stylesheet ships in parts under `@sheetwrite/core/styles/`: `grid.css` (always needed), `formula-help.css`, `find.css`, `ribbon.css`, `panels.css`, `context-menu.css`, `tabs.css`, `charts.css`, `icons.css` and `dashboard.css`. A grid with only `grid.css` ships about 5 KB of CSS instead of 89.5 KB. `styles.css` imports every part, so an app that imports it looks the same as before. The framework adapters have the same parts, for example `@sheetwrite/react/styles/ribbon.css`. In a development build, a widget whose part is missing logs one warning that names the part.
  
  The command icon sheet is now its own file, `styles/icons.svg`, which `icons.css` loads, instead of a `data:` URL inside the stylesheet. Only pages that show icons download it, and the browser caches it. `@sheetwrite/core/icons.svg` still points at the same sheet.
  
  Upgrade checklist:
  
  - Nothing to do if you import `styles.css` with Vite, webpack or Next.js: they copy `icons.svg` into the build.
  - With esbuild, give `.svg` files a loader, for example `loader: { ".svg": "file" }`. Without one, the build fails with `No loader is configured for ".svg" files: icons.svg`.
  - If you set `--sheetwrite-icon-sheet` only because your Content Security Policy blocks `data:` images, you can remove it: the default sheet is now a file from your own origin.
  - To ship less CSS, replace `styles.css` with the parts your grid uses, `grid.css` first. The docs page on styles lists which part each widget needs.

- [#286](https://github.com/chh-ay/sheetwrite/pull/286) [`a6eefc5`](https://github.com/chh-ay/sheetwrite/commit/a6eefc5842d994b1ebf3ed699c74cc762c87377b) Thanks [@chh-ay](https://github.com/chh-ay)! - Hosts can register synchronous JavaScript functions that formulas call, on the full engine (`@sheetwrite/formulas`). Import `registerFunction(store, metadata, implementation)` and `unregisterFunction(store, name)` from `@sheetwrite/core/functions`; an application that does not import that entry carries none of its JavaScript, and the default engine binary does not change. On the default engine, `registerFunction` throws a `SheetwriteError` with code `optional-backend-unavailable`. A thrown error or a result that is not a number, text, boolean or `null` shows `#VALUE!`. A workbook that calls a function that is not registered shows `#NAME?`. `listFunctions(store)` returns the metadata of the built-in functions of the active engine and of the host functions in one list.

- [#797](https://github.com/chh-ay/sheetwrite/pull/797) [`9571bc1`](https://github.com/chh-ay/sheetwrite/commit/9571bc1cc57ceb07fbb5aef41f6bb50d46003b41) Thanks [@chh-ay](https://github.com/chh-ay)! - Cut and paste moves cells, as Excel's Cut and Paste does. Cut no longer empties its cells: it marks them with a moving dashed border, and the next paste moves their values, formulas, formats, notes, hyperlinks and merged cells with one new `moveCells` document operation. Every formula, defined name and chart that refers to a moved cell follows it, on the same sheet or to another one, and a reference to a cell the paste replaces becomes `#REF!`, as in Excel. A formula inside the moved block keeps pointing at the same cells. Esc, an edit, another copy or a structural change ends the cut. The move is one undo step and syncs as one operation; rebase treats it like a row move. The `"cut"` commit reason is no longer emitted.
  
  The engines add `CellStore.moveCells` and `CellStore.moveCellsLosses`.

- [#479](https://github.com/chh-ay/sheetwrite/pull/479) [`1aada28`](https://github.com/chh-ay/sheetwrite/commit/1aada28341741ee998205962f203179a87c6c5b9) Thanks [@chh-ay](https://github.com/chh-ay)! - Dashboards show KPI cards ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). A `DashboardKpiItem` (`kind: "kpi"`) shows the value of one data model measure, in the filter context of the dashboard's slicers, with an optional caption and number format. **Insert › Dashboard › KPI Card** adds one.

- [#478](https://github.com/chh-ay/sheetwrite/pull/478) [`4b705e2`](https://github.com/chh-ay/sheetwrite/commit/4b705e28bf9a003192d234b7e3becd385fe1481b) Thanks [@chh-ay](https://github.com/chh-ay)! - Dashboards show PivotCharts ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). `ChartDefinition.pivot` names a pivot on the same sheet; the chart shows its row items as categories and each value field, for each column item, as a series, without subtotals or totals, as an Excel PivotChart does. The new `DashboardChartItem` (`kind: "chart"`) shows such a chart in a dashboard box, and **Insert › Charts › PivotChart** adds both in one undo step. Slicers filter the chart with its pivot.

- [#416](https://github.com/chh-ay/sheetwrite/pull/416) [`9669e3c`](https://github.com/chh-ay/sheetwrite/commit/9669e3c83b42c23c9705477295baacc0b4c421fa) Thanks [@chh-ay](https://github.com/chh-ay)! - Add dashboard sheets ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). A sheet with `kind: "dashboard"` has no cells, rows or columns, and holds pivot and slicer items on a grid of 12 columns. The new `setDashboardItem` and `removeDashboardItem` operations are admitted (items stay inside the grid and do not overlap), undone, rebased, saved, synchronized and restored by version history. `SheetwriteStore` gets `getDashboard`, `setDashboardItem` and `removeDashboardItem`, and `grid.addSheet({ name, kind: "dashboard" })` adds a dashboard. New types: `SheetKind`, `Dashboard`, `DashboardBox`, `DashboardItem`, `DashboardPivotItem` and `DashboardSlicerItem`.

- [#467](https://github.com/chh-ay/sheetwrite/pull/467) [`acbd1e2`](https://github.com/chh-ay/sheetwrite/commit/acbd1e2864bfe552c30efd5303ec3ee9e215e721) Thanks [@chh-ay](https://github.com/chh-ay)! - Slicers filter dashboards ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). The slicers of a dashboard filter every pivot on it whose table reaches the slicer's table through many-to-one relationships, as report filters added when the pivot computes; the saved definitions do not change. In an editable grid a slicer selection is a saved, synced, undoable change; in a read-only grid it filters only that viewer's view. Insert › Filters › Slicer opens the Insert Slicers list on a dashboard.

- [#438](https://github.com/chh-ay/sheetwrite/pull/438) [`afa9bcc`](https://github.com/chh-ay/sheetwrite/commit/afa9bcc25a08321681187f8c300ff05b5e863271) Thanks [@chh-ay](https://github.com/chh-ay)! - Show dashboards ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). While a dashboard sheet is active, the grid shows its pivot and slicer items over the cells, from a chunk that loads the first time a dashboard is shown. Items move and resize with the mouse and with the keyboard; each step is one undo step. Slicer items list their column's values and save the values the user keeps. Insert › New Dashboard (`grid.actions.newDashboard()`, command state `newDashboard`) adds a dashboard, and on a dashboard Insert › PivotTable asks for a table and adds the pivot to the first free place. Pivots on a dashboard compute without placing output in cells; `getPivotResult` reports their status and size, and the dashboard view shows their cells.

- [#480](https://github.com/chh-ay/sheetwrite/pull/480) [`8298eda`](https://github.com/chh-ay/sheetwrite/commit/8298edad91dc51947941284785a83a2a662cecb1) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes dashboards ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). Excel has no dashboard sheet, so each dashboard becomes a worksheet of its current values: pivot results, slicer selections and KPI values from the top-left of each item's box, and PivotCharts as native charts with literal data. The dashboard is saved in the Sheetwrite metadata and opens as a dashboard again. Core passes the computed values to the backend in the export context (`DashboardExport`, `DashboardItemExport`).

- [#396](https://github.com/chh-ay/sheetwrite/pull/396) [`b59c0af`](https://github.com/chh-ay/sheetwrite/commit/b59c0afccb201c5fb5d22584d311543e717ef71b) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Data › Data Tools › Data Model and Relationships to the full ribbon, the compact ribbon and the toolbar ([#229](https://github.com/chh-ay/sheetwrite/issues/229)). Both open the data model panel, which loads on first use: it lists the workbook tables and the relationships with their key status, and creates, edits and deletes relationships as single undo steps. Data Model appears when the workbook has a table, and Relationships when it has two. As Excel does, the panel does not keep a relationship whose lookup keys repeat or whose key types differ.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Data › Data Validation opens Excel's Data Validation dialog for the selection, with Settings, Input Message and Error Alert tabs, Clear All, and "Apply these changes to all other cells with the same settings". OK applies the rule to the selected cells as one undoable step; a larger rule keeps its other cells. When the selection holds several kinds of rule, or cells with and without one, Excel's question comes first. The command is also `grid.actions.dataValidation()`.
  
  `DataValidationCondition` gains Excel's other Allow choices: `{ kind: "any" }`, `{ kind: "time" }`, `{ kind: "custom", formula }`, and a list whose items come from a range or a defined name, `{ kind: "list", source: "=$H$2:$H$5" }` or `"=Regions"`; the list shows the cells' current values. Comparison bounds may be formulas, such as `"=TODAY()"`. `DataValidationRule.inCellDropdown: false` hides a list's arrow and list, as Excel's "In-cell dropdown" does. Formulas are relative to the rule's top-left cell and follow inserted and deleted rows and columns. A list compares text without case, and a text length rule measures numbers too, as in Excel.
  
  XLSX import and export keep every Data Validation type, formula sources and bounds, and the dropdown flag. Before, formula-based rules and the time, custom and any-value types were dropped.
  
  The engine's `previewFormulaWith` evaluates a formula as if a cell held a given value, without changing the store; a custom rule checks a typed value with it before the value is stored.

- [#343](https://github.com/chh-ay/sheetwrite/pull/343) [`1f2c4b0`](https://github.com/chh-ay/sheetwrite/commit/1f2c4b004364b864901c70303a661146c8e45911) Thanks [@chh-ay](https://github.com/chh-ay)! - Add defined-name formulas and a lazy Name Manager under Formulas › Defined Names in the ribbon, compact ribbon, and toolbar. Names can hold constants, calculated values, references, or a reusable LAMBDA. Saves and deletes use document transactions, undo/redo, and collaboration.
  
  Plain named formulas evaluate in both engines. Named LAMBDA calls require the full engine; the default engine keeps and round-trips definitions but returns `#NAME?` when called. Recursive calls stop at 64 nested calls with `#NUM!`, below Excel's parameter-dependent allowance.
  
  A concurrent structural edit and a named-formula edit conflict and force a document reload. The pending edit remains available for host recovery; it is not rewritten across the remote structural edit.
  
  Keep defined-name formulas and scope in native XLSX. The engine converts Excel's future-function, LET binding, and LAMBDA parameter prefixes without changing quoted text or reference names. Formula-name conversion reuses the document engine or releases a temporary instance; range-only workbooks do not load one.

- [#489](https://github.com/chh-ay/sheetwrite/pull/489) [`ea18b3e`](https://github.com/chh-ay/sheetwrite/commit/ea18b3e1dceab79231f8df7aa21895f80ef556a3) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid has Excel's **Data › Queries & Connections › Edit Links** panel for workbooks with external links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). It lists each linked workbook with its location and status, and runs **Update Values**, **Change Source** and **Break Link** as one undoable change each. The command shows only while the workbook has links, and the panel loads as its own chunk on first use. `connectExternalLinks(grid, resolve)` from `@sheetwrite/core/external-links` gives the panel a resolver for **Update Values**; without one, the panel offers **Change Source** and **Break Link** only. The ribbon and the toolbar now also update which commands show after document changes, not only after command-state changes.

- [#296](https://github.com/chh-ay/sheetwrite/pull/296) [`50a75e6`](https://github.com/chh-ay/sheetwrite/commit/50a75e6b993b75c1ca8c63ec261dd24e49d6ebe7) Thanks [@chh-ay](https://github.com/chh-ay)! - A WASM trap in the engine now stops the engine with the new error code `engine-failed` (operation `engine`) instead of an untyped `RuntimeError`. The call that trapped throws it. Every grid on that engine emits the new `engine-failed` grid event once, keeps its last frame and becomes read-only; `setReadOnly(false)` does not undo this. Stores on that engine refuse `applyTransaction`, `recalculateVolatile` and `loadPage` with the same code. Call `initSheetwrite()` again and create a new grid from a saved document to continue. The restart uses the compiled module again.
  
  Worker renderer failures are now typed `renderer-fallback` errors with `context.failure`: `spawn`, `crash`, `protocol`, `timeout` or `fatal`. A reply or request that one side cannot read stops the worker and falls back to the canvas renderer, where it was ignored before.
  
  Engine loading and memory release failures are typed too: `getEngine` before `initSheetwrite()` reports `initialization-required`, an engine change or a concurrent source reports `initialization-failed`, and a `releaseEngineMemory()` preparation that runs out of memory reports `resource-limit` (a trap reports `engine-failed`).
  
  Upgrade checklist:
  
  - If you catch errors from grid or store calls, handle `error.code === "engine-failed"`: destroy the grid, `await initSheetwrite()` and create a new grid from your last saved document. Do not read the failed grid or store for the document.
  - If you check `renderer-fallback` errors by message, use `error.context.failure` instead.
  - If you `switch` over `SheetwriteErrorCode` or `SheetwriteErrorOperation` without a default case, add `engine-failed` and `engine`.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The `edit-begin` and `edit-commit` events carry `sheetAddress`, and the `selection` event `sheetFocus`: the cell in sheet rows next to the view-row address they already report. Under a filter, hidden rows or a view sort the two differ; use the sheet address to store or look up data.

- [#775](https://github.com/chh-ay/sheetwrite/pull/775) [`c424d11`](https://github.com/chh-ay/sheetwrite/commit/c424d11d0da598f36239782425e91aba306cc897) Thanks [@chh-ay](https://github.com/chh-ay)! - The fill handle follows Excel's AutoFill. It continues a series along the drag direction, also to the left and right: one date counts by days, numbers with a constant step continue it and other numbers continue their linear trend, day and month names continue, and text ending in a number counts up. One number, formulas and other text are copied. Filled cells take the source cell's format. Ctrl (Option on a Mac) swaps counting and copying, a double-click on the fill handle fills down as far as the next column's data, and the new `fillDown` (Mod+D) and `fillRight` (Mod+R) keyboard actions copy the selection's first row or column into the rest.

- [#380](https://github.com/chh-ay/sheetwrite/pull/380) [`df99575`](https://github.com/chh-ay/sheetwrite/commit/df9957517d2f9f513d9da546fa6b9e2f7752f17f) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds Excel's Bessel functions `BESSELJ`, `BESSELY`, `BESSELI` and `BESSELK` ([#274](https://github.com/chh-ay/sheetwrite/issues/274)). They use the approximations that give Excel's published results. These are accurate to about 1E-8.
  
  The default engine does not change.

- [#371](https://github.com/chh-ay/sheetwrite/pull/371) [`9667e81`](https://github.com/chh-ay/sheetwrite/commit/9667e815c363f3ae03f5896273c3559a2a8aceda) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds the 34 statistical function names that Excel keeps for workbooks from Excel 2007 and earlier, so these workbooks no longer show `#NAME?` ([#273](https://github.com/chh-ay/sheetwrite/issues/273)):
  
  - `STDEV`, `STDEVP`, `VAR`, `VARP`, `MODE` and `COVAR` give the results of `STDEV.S`, `STDEV.P`, `VAR.S`, `VAR.P`, `MODE.SNGL` and `COVARIANCE.P`. `STDEV`, `STDEVP`, `VAR` and `VARP` read 3-D references, and these five list functions read unions.
  - `BETAINV`, `BINOMDIST`, `CHIDIST`, `CHIINV`, `CONFIDENCE`, `EXPONDIST`, `FDIST`, `FINV`, `GAMMADIST`, `GAMMAINV`, `LOGINV`, `NORMDIST`, `NORMINV`, `NORMSINV`, `POISSON`, `TINV` and `WEIBULL` give the results of their newer distribution functions. `CHIDIST` and `FDIST` are right-tailed, and `TINV` is two-tailed.
  - `BETADIST`, `LOGNORMDIST` and `NORMSDIST` always return the cumulative probability. `HYPGEOMDIST` and `NEGBINOMDIST` return the probability mass. `TDIST(x, deg_freedom, tails)` returns one or both tails of a non-negative `x`. `CRITBINOM` returns the smallest number of successes whose cumulative binomial probability is at least `alpha`.
  - `CHITEST`, `FTEST`, `TTEST` and `ZTEST` return the probability of the chi-squared, F, Student's t and z test statistics. `TTEST` supports paired, equal-variance and unequal-variance tests.
  
  The default engine does not change.

- [#379](https://github.com/chh-ay/sheetwrite/pull/379) [`466708a`](https://github.com/chh-ay/sheetwrite/commit/466708a5b45ab4774e6eafd27a79f824ea8a9591) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds Excel's complex number functions ([#274](https://github.com/chh-ay/sheetwrite/issues/274)): `COMPLEX` and the 25 `IM*` functions, such as `IMSUM`, `IMPRODUCT`, `IMDIV`, `IMEXP` and `IMSQRT`. They read and write complex numbers in Excel's text form, such as `3+4i` or `2-j`. Each part of a result has 15 significant digits. `IMSUM` and `IMPRODUCT` skip blank cells in a range.
  
  The default engine does not change.

- [#381](https://github.com/chh-ay/sheetwrite/pull/381) [`19ac121`](https://github.com/chh-ay/sheetwrite/commit/19ac1213c5f1323b339d05e8a0dcb32cbdeb7307) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds Excel's `CONVERT` function ([#274](https://github.com/chh-ay/sheetwrite/issues/274)). It converts between the units of Excel's 13 unit groups. Metric units take decimal prefixes, and `bit` and `byte` also take binary prefixes. Each factor is the exact definition of the unit, so a result can differ from Excel in the last digits.
  
  The default engine does not change.

- [#392](https://github.com/chh-ay/sheetwrite/pull/392) [`c67bb48`](https://github.com/chh-ay/sheetwrite/commit/c67bb489582f6920810aeba2f020ae5d4bec6266) Thanks [@chh-ay](https://github.com/chh-ay)! - More Excel statistics functions ([#277](https://github.com/chh-ay/sheetwrite/issues/277)):
  
  - Both engines add `AVERAGEA`, `MAXA`, `MINA`, `STDEVA`, `STDEVPA`, `VARA` and `VARPA`. A logical value counts as 1 or 0 and text in a reference counts as 0. Text typed as an argument is read as a number. Empty cells are skipped.
  - The full engine adds `BINOM.DIST.RANGE`, `BINOM.INV`, `HYPGEOM.DIST` and `NEGBINOM.DIST` (with the cumulative form), `GAMMALN.PRECISE`, and the current test names `CHISQ.TEST`, `F.TEST`, `T.TEST` and `Z.TEST`.

- [#376](https://github.com/chh-ay/sheetwrite/pull/376) [`cc07fea`](https://github.com/chh-ay/sheetwrite/commit/cc07fea9c9c6d2781fa829cafae4c0bfb40f4079) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds 23 of Excel's engineering functions ([#274](https://github.com/chh-ay/sheetwrite/issues/274)):
  
  - Base conversion between binary, octal, decimal and hexadecimal: `BIN2DEC`, `DEC2HEX`, `HEX2OCT` and the other nine pairs. Binary, octal and hexadecimal numbers have at most 10 digits, and 10 digits with the highest bit set are negative, in two's complement.
  - Bit functions on integers from 0 to 2^48 - 1: `BITAND`, `BITOR`, `BITXOR`, `BITLSHIFT` and `BITRSHIFT`.
  - `DELTA`, `GESTEP`, `ERF`, `ERF.PRECISE`, `ERFC` and `ERFC.PRECISE`.
  
  The default engine does not change.

- [#796](https://github.com/chh-ay/sheetwrite/pull/796) [`7c0f093`](https://github.com/chh-ay/sheetwrite/commit/7c0f093e18ac730a70623d292b86113d908d35fd) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's keys for formats, rows and columns, and the Format Cells dialog:
  
  - Ctrl/Cmd + Shift + ~ ! @ # $ % ^ apply the General, Number, Time, Date, Currency, Percentage and Scientific formats with Excel's codes.
  - Ctrl/Cmd + 9 hides the selected rows and Ctrl/Cmd + Shift + 9 shows the hidden rows inside the selection; Ctrl/Cmd + 0 and Ctrl/Cmd + Shift + 0 do the same for columns.
  - Ctrl/Cmd + + (Ctrl/Cmd + Shift + =, or the keypad +) inserts and Ctrl/Cmd + - deletes: whole selected rows or columns at once, and for any other range an Insert or Delete dialog asks for entire rows or entire columns, with Excel's default. New actions: `grid.actions.insertCells(options?)` and `grid.actions.deleteCells(options?)`. They apply before they return, without a dialog, as Excel's `Range.Insert` and `Range.Delete` do in a macro: `{ entire: "row" }` or `{ entire: "column" }` chooses for a range that is neither whole rows nor whole columns, and without it the range's shape chooses, as the dialog's default does. `{ ask: true }` opens the dialog, as the keys do.
  - Ctrl/Cmd + 1, the context menu's new Format cells… item and `grid.actions.formatCells()` open Format Cells, with Number, Alignment, Font, Border and Fill tabs. OK applies what changed as one undoable step. `grid.actions.formatCells({ style, border })` applies a format the same way from code, before it returns, without the dialog.
  - The commands apply when they are called. Only the Insert, Delete and Format Cells dialogs load on first use, and keys pressed while one loads reach it once it opens.
  - New `KeyboardAction` names, which `config.keyboard.bindings` can rebind: `formatGeneral`, `formatNumber`, `formatTime`, `formatDate`, `formatCurrency`, `formatPercent`, `formatScientific`, `hideRows`, `unhideRows`, `hideColumns`, `unhideColumns`, `insertCells`, `deleteCells` and `formatCells`. New context-menu action: `formatCells`.

- [#426](https://github.com/chh-ay/sheetwrite/pull/426) [`27bb47b`](https://github.com/chh-ay/sheetwrite/commit/27bb47bd95cfa5f8b35df9add770486b48a0b754) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds `GETPIVOTDATA` ([#280](https://github.com/chh-ay/sheetwrite/issues/280)). It reads a value cell of a pivot table: the data field by its source name or caption (`"Sales"` or `"Sum of Sales"`), the pivot by any cell of its output, and field and item pairs in any order, with numbers and date serials as items. A pivot, field or item that the output does not show gives `#REF!`, as in Excel. Formulas that use it recompute when the pivot output changes, including pivots over the data model.
  
  The default engine does not change.

- [#399](https://github.com/chh-ay/sheetwrite/pull/399) [`b08cb80`](https://github.com/chh-ay/sheetwrite/commit/b08cb80b3d3a29e34336b2c9cf65f4b8fae74840) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add Excel's information functions `ERROR.TYPE`, `INFO`, `ISEVEN`, `ISODD`, `ISNONTEXT`, `ISREF`, `SHEET` and `SHEETS` ([#278](https://github.com/chh-ay/sheetwrite/issues/278)). `SHEET` and `SHEETS` count every sheet in tab order, hidden sheets too, and recompute when a sheet is added, removed, renamed or moved.
  
  `INFO` returns the sheet count for `"numfile"` and `"Automatic"` for `"recalc"`. It returns `#N/A` for `"directory"`, `"origin"`, `"osversion"`, `"release"` and `"system"`, which describe the desktop program. `STOCKHISTORY` stays unsupported by design, with the other external data functions.

- [#774](https://github.com/chh-ay/sheetwrite/pull/774) [`5f46072`](https://github.com/chh-ay/sheetwrite/commit/5f46072df5a254ea92d046888d5cd44444008161) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid's keys follow Excel's defaults.
  
  - **Active cell.** Extending a selection with Shift+Arrow, Shift-click or a drag keeps the cell it started from active; typing edits that cell. `getSelection()` reports it as `active` on a range, row, column or multi selection when it is not the first cell, and `setSelection` accepts it. The name box and formula bar show it.
  - **Enter and Tab** move the active cell (Shift reverses) instead of opening the editor or leaving the grid. Inside a selected range they move within it and keep it; typing there keeps the range, and Ctrl/Cmd+Enter writes the entry into every selected cell, shifting relative references.
  - **Editor modes.** Typing opens Enter mode, where arrow keys commit and move, or after an operator in a formula point at cells (Shift stretches the reference). F2 and double-click open Edit mode with the caret at the end; F2 switches modes. Shift+Enter commits and moves up. F4 cycles the reference at the caret through `A1`, `$A$1`, `A$1` and `$A1`. A picked reference stays replaceable by the next click until you type.
  - **End mode and Ctrl+End.** End then an arrow jumps like Ctrl+Arrow; Ctrl+End goes to the last used cell.
  - **Backspace** clears only the active cell and opens it; Escape restores it. Delete still clears the selection.
  - **New rebindable actions:** `bold` (Mod+B, Mod+2), `italic` (Mod+I, Mod+3), `underline` (Mod+U, Mod+4), `strikethrough` (Mod+5), `insertDate` (Mod+;) and `insertTime` (Mod+Shift+;). A context-menu item that already used one of these keys now conflicts; rebind or set the action to `null`.
  - **Row numbers** select rows on click, and a drag across row numbers or column letters extends the selection.

- [#401](https://github.com/chh-ay/sheetwrite/pull/401) [`916b452`](https://github.com/chh-ay/sheetwrite/commit/916b452044664a2753150a7e061c6d08b369f5f4) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add `LOOKUP` and `TRIMRANGE` ([#280](https://github.com/chh-ay/sheetwrite/issues/280)). `LOOKUP` has the vector form and the array form, which searches the first row of an array wider than it is tall and the first column otherwise. `TRIMRANGE` removes leading and trailing blank rows and columns; a range with no value is `#REF!`, as in Excel.
  
  `GETPIVOTDATA` is not added yet: formulas cannot read pivot results until the pivot API can answer a field and item query.

- [#382](https://github.com/chh-ay/sheetwrite/pull/382) [`5474c76`](https://github.com/chh-ay/sheetwrite/commit/5474c76349cf2bfa491893be1548ef274ca94904) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds Excel's 32 remaining financial functions ([#275](https://github.com/chh-ay/sheetwrite/issues/275)):
  
  - Coupon dates and days: `COUPDAYBS`, `COUPDAYS`, `COUPDAYSNC`, `COUPNCD`, `COUPNUM` and `COUPPCD`.
  - Accrued interest, prices, yields and durations of bonds: `ACCRINT`, `ACCRINTM`, `PRICE`, `YIELD`, `DURATION` and `MDURATION`, and `ODDFPRICE`, `ODDFYIELD`, `ODDLPRICE` and `ODDLYIELD` for an odd first or last period.
  - Discounted securities and Treasury bills: `DISC`, `INTRATE`, `PRICEDISC`, `PRICEMAT`, `RECEIVED`, `YIELDDISC`, `YIELDMAT`, `TBILLEQ`, `TBILLPRICE` and `TBILLYIELD`.
  - Depreciation: `VDB`, `AMORDEGRC` and `AMORLINC`.
  - `DOLLARDE`, `DOLLARFR` and `ISPMT`.
  
  All five day-count bases follow Excel's rules.
  
  The default engine does not change.

- [#794](https://github.com/chh-ay/sheetwrite/pull/794) [`591b0a7`](https://github.com/chh-ay/sheetwrite/commit/591b0a75626aad87d4e7b6447602883088d5e8e2) Thanks [@chh-ay](https://github.com/chh-ay)! - The sheet tab menu follows Excel's: Insert, Rename, Move or Copy…, Tab color, Hide and Remove.
  
  - **Insert** adds a sheet before the tab. `AddSheetInput.index` sets the position of a new sheet.
  - **Move or Copy…** opens a dialog that moves a sheet before another one, or copies it with "Create a copy". The new `grid.copySheet(id, { index?, name? })` makes the copy and returns its result, whose `sheet` is the copy's ID, as `addSheet` does: it is named like `Sales (2)`, references to the sheet itself refer to the copy, its tables get new names (`Sales` becomes `Sales2`) and its sheet-scoped names come along.
  - **Tab color** colors a tab with one of Excel's standard colors, or No Color. The new `grid.setSheetTabColor(id, color)`, `Sheet.tabColor` and `SheetSnapshot.tabColor` hold it, the `setSheetMeta` operation takes `tabColor`, and XLSX files read and write it.
  - Ctrl+PageDown and Ctrl+PageUp switch to the next and previous visible sheet, and so do Excel for the web's Ctrl+Alt+PageDown and Ctrl+Alt+PageUp, because browsers keep Ctrl+PageDown and Ctrl+PageUp for their own tabs. They are the new rebindable keyboard actions `nextSheet` and `previousSheet`. A host binding that already uses these keys now raises `shortcut-conflict`.

- [#400](https://github.com/chh-ay/sheetwrite/pull/400) [`9968bc5`](https://github.com/chh-ay/sheetwrite/commit/9968bc5511decc2a7aa7ce2f9c06861d0c52ae4f) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine adds Excel's byte, width and Thai text functions ([#279](https://github.com/chh-ay/sheetwrite/issues/279)):
  
  - `LENB`, `LEFTB`, `RIGHTB`, `MIDB`, `REPLACEB`, `FINDB` and `SEARCHB` count one byte per character, as Excel does when the default editing language is not a double-byte language.
  - `ASC` changes full-width ASCII characters, the ideographic space and katakana to half-width forms, and `DBCS` changes them back. A voiced katakana such as ガ becomes ｶﾞ.
  - `BAHTTEXT` writes a number as Thai words in baht and satang.
  
  The default engine does not change.
  
  `DETECTLANGUAGE`, `TRANSLATE` and `PHONETIC` stay unsupported by design: formula evaluation calls no translation service and cells store no furigana.

- [#391](https://github.com/chh-ay/sheetwrite/pull/391) [`675dd15`](https://github.com/chh-ay/sheetwrite/commit/675dd15b224763ebda96f5f0e06bceee908efcee) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add 30 Excel math functions ([#276](https://github.com/chh-ay/sheetwrite/issues/276)):
  
  - Trigonometry: `SIN`, `COS`, `TAN`, `COT`, `CSC`, `SEC`, `ASIN`, `ACOS`, `ATAN`, `ATAN2` and `ACOT`.
  - Hyperbolic functions: `SINH`, `COSH`, `TANH`, `COTH`, `CSCH`, `SECH`, `ASINH`, `ACOSH`, `ATANH` and `ACOTH`.
  - Angles: `DEGREES` and `RADIANS`.
  - Numerals: `ROMAN` (all five forms), `ARABIC`, `BASE` and `DECIMAL`.
  - Rounding: `CEILING.PRECISE`, `FLOOR.PRECISE` and `ISO.CEILING`.

- [#500](https://github.com/chh-ay/sheetwrite/pull/500) [`6ec955a`](https://github.com/chh-ay/sheetwrite/commit/6ec955a0d74c229dfc7eeeb61631b02f69b101d4) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas can use the defined names of a linked workbook, as Excel does: `Budget.xlsx!Total`, `'C:\Reports\Budget.xlsx'!Total`, or `[Budget.xlsx]Annual!Total` for a name of one sheet. A name shows the saved values of the cells it refers to, and `#REF!` when the link does not hold it.
  
  - `ExternalLink.names` (type `ExternalLinkName`: `name`, `refersTo` and an optional `sheet`) keeps the names of a link in snapshots. `validateWorkbookSnapshot` checks their shape.
  - The store gives each name to the engine as a defined name spelled as formulas write it (`'[Budget.xlsx]'!Total`), whose references name the link's sheets. Both engines resolve every spelling of a link name to it, without case or folder.
  - XLSX import reads the `definedNames` of each external link part and turns `[1]!Total` into `Budget.xlsx!Total`; before, such formulas were kept as text. Export writes `[1]!Total` and the names back.
  - Change Source and Break Link also cover formulas that use a name of the link.

- [#481](https://github.com/chh-ay/sheetwrite/pull/481) [`7a7ba88`](https://github.com/chh-ay/sheetwrite/commit/7a7ba88f7c7f17b9527aa4384a4073899e0372b7) Thanks [@chh-ay](https://github.com/chh-ay)! - Hosts can update, re-point and break external workbook links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). The commands load only from `@sheetwrite/core/external-links`, so an application that does not import them carries none of their code:
  
  - `updateExternalLinks(grid, resolve, books?)` asks the host's `ExternalLinkResolver` for the current values of each link, as Excel's "Update Values" does. It saves them in one undoable change and returns a status per link: `updated`, `unavailable` (the resolver gave `null`) or `failed`.
  - `changeExternalLinkSource(grid, book, { book, target })` points the formulas that name a workbook at another one, as "Change Source" does, and keeps the saved values until the next update.
  - `breakExternalLinks(grid, books)` replaces the formulas that read those workbooks with their values and removes the links, as "Break Link" does.
  - `listExternalLinks(grid)` returns the links. The entry also exports the formula-text helpers for external references (`rewriteExternalSheets`, `externalSheetText`, `formulaContainsExternalReference`, `formulaCallsExternalData`), which the XLSX codec now uses.
  
  A new document operation, `{ op: "setExternalLinks"; links }`, replaces the saved values of all links. It is undoable, syncs to collaborators, persists, and is restored with a workbook version. Excel clears Undo after "Update Values" and "Break Link"; Sheetwrite keeps them undoable, and an undo restores both the links and the formulas.
  
  In both engines, a formula that names a linked workbook reads the link as soon as it is added, also when the formula was entered first. `CellStore.removeExternalSheet(book, sheet)` removes a link sheet, and formulas that read it show `#REF!` and keep their text.

- [#887](https://github.com/chh-ay/sheetwrite/pull/887) [`98e297c`](https://github.com/chh-ay/sheetwrite/commit/98e297c10008b81ef8c475e30da0a4999e1ec2d2) Thanks [@chh-ay](https://github.com/chh-ay)! - While the fill handle is dragged, every new cell on screen shows the value it will get, as faint text, so the whole series shows before the release. Esc ends a fill-handle drag without filling, as in Excel.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The find bar has Excel's Find Options and Find All.
  
  - **⋯ Options** shows Within (Sheet, Workbook), Search (By Rows, By Columns), Look in (Formulas, Values, Notes), Match case and Match entire cell contents.
  - **≡ Find all** lists every match with its sheet, cell, value and formula, with a "12 cells found" count. Click a result, or use the arrow keys, to go to it.
  - On Windows and Linux, Alt and the letter of Excel's dialog reach each control (Alt+C Match case, Alt+I Find All, Alt+T Options, and so on).
  - `SearchOptions` takes `within: "workbook"`, which searches every visible sheet in tab order, `searchBy: "columns"`, and `lookIn: "notes"`. Find Next moves on to the next sheet with a match. Replace with `lookIn: "notes"` rewrites note text.
  - `grid.selectMatch(index)` makes one match of the current search the active match and shows it, as clicking a Find All result does.
  - `grid.getCellText(addr)` returns the text a cell shows, through its number format; Find All's Value column uses it.

- [#788](https://github.com/chh-ay/sheetwrite/pull/788) [`abbd833`](https://github.com/chh-ay/sheetwrite/commit/abbd833c1b778fd542e498183c9cae15a80b61f0) Thanks [@chh-ay](https://github.com/chh-ay)! - Find takes Excel's wildcards and looks in formulas by default, as Excel's Find does.
  
  - `*` matches any run of characters, `?` one character, and `~` makes the next `*`, `?` or `~` literal. A search for a literal `*` or `?` now needs `~*` or `~?`.
  - A formula cell is searched by its formula text unless the new `SearchOptions.lookIn` is `"values"`. `grid.search("A1")` finds `=A1*2`, and a search that used to match a formula's result needs `lookIn: "values"`.
  - Replace rewrites formula text when looking in formulas, and replaces what a wildcard pattern matches. A replacement that would leave a formula the engine cannot read leaves that cell unchanged.
  - `SheetwriteStore.searchCells` and `searchCellsFlat` take the same `lookIn` option, and the engine's `search` takes a sixth argument, `formulas`.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Format Cells previews the new format on the selected cells while it is open. As you change the number format, alignment, font, border or fill, the selection shows the result at once: negative numbers, zeros, `####` in a narrow column and borders show on every selected cell, where Excel shows only the dialog's one sample. The preview changes only what the grid draws; nothing reaches the document, the undo history or collaborators before OK, and Cancel or Escape puts the cells back as they were.

- [#850](https://github.com/chh-ay/sheetwrite/pull/850) [`8a0b26d`](https://github.com/chh-ay/sheetwrite/commit/8a0b26dbaede23d57ed1264036022eb1d71df099) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula AutoComplete lists defined names and tables with the functions, a table's columns after `Table1[`, and the values of arguments such as `TRUE - Approximate match` and `FALSE - Exact match` for VLOOKUP's last argument, as Excel does. The argument guide uses Excel's argument names, such as `SUMIF(range, criteria, [sum_range])`. `analyzeFormula` takes the names and tables to list as a new optional fourth argument, `FormulaCompletion.matches` now holds `FormulaCompletionItem`s (`kind`, `name`, `insert`, `description`, and `function` for a function), and `FormulaArgumentMetadata` has `choices`.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula help offers a fix for a live error while you type: "Add the missing )", "Remove the extra )", "Did you mean SUM?" for an unknown function, and "Did you mean SalesUnits?" for a misspelled defined name or table. A click or Tab applies it and the edit stays open.

- [#301](https://github.com/chh-ay/sheetwrite/pull/301) [`08fbebf`](https://github.com/chh-ay/sheetwrite/commit/08fbebfd3b654070de6edbd15d4d72398eb5198d) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula help in the cell editor and the formula bar. Autocomplete lists the built-in functions of the active engine and the store's custom functions; an argument guide shows the signature of the function around the caret with the current argument in bold; syntax errors, unknown names and wrong argument counts are underlined while you type; and each reference gets a colour in the text and the same colour on its range in the grid. **Formulas › Formula Auditing › Explain Formula** opens a side panel that describes the formula in the focus cell from function metadata. The function list is an ARIA listbox, and the guide is a polite live region. Formula help loads on the first formula edit, and the panel on first use, so they add almost nothing to the grid's first download. Host editors can use the same analysis: `analyzeFormula(text, cursor, functions)` from `@sheetwrite/core/functions` returns the tokens, references, call at the cursor, completions and problems of a formula. The Formulas tab now always shows; Insert Function in it still needs custom functions.

- [#644](https://github.com/chh-ay/sheetwrite/pull/644) [`4c3de4c`](https://github.com/chh-ay/sheetwrite/commit/4c3de4c4d0b72742ea61d07465a7c1b24f23c316) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula help previews the result of a formula while you type. The engines add `previewFormula`, which evaluates a formula text in a cell without changing the store, and `@sheetwrite/core/functions` exports `previewFormula` for host editors. RAND, RANDBETWEEN and host functions are never run for a preview, and a preview that would read or build too much returns `cost-limit`. A range read is charged before its cells are scanned, so once a preview passes a limit no later range read scans any cells, even where `IFERROR` catches the refusal.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Fraction and Text number formats work as in Excel.
  
  - Fraction codes such as `# ?/?`, `# ??/??`, `# ???/???`, `# ?/4`, `# ??/16` and `# ??/100` show the closest fraction (or the fixed number of parts) in cells and in `TEXT()`: `5.25` with `# ?/?` shows `5 1/4`. They used to show a rounded whole number in cells and stray digits in `TEXT()`.
  - The Text format `@` shows a number as General would; a cell used to show nothing. What you type into a cell formatted as Text stays text exactly as typed, so `0123` keeps its zero and `=A1` is not a formula.
  - An entry typed into a cell keeps the cell's formatting, as in Excel, with Enter, Tab and Ctrl+Enter alike. It used to clear the cell's style, bold and number format included.
  - Format Cells has the Fraction and Text categories, and the Home number format list has Fraction and Text.
  - `parseCellInput` takes the cell's effective number format as an optional third argument, so a formula bar keeps Text cells' input as text too.

- [#1028](https://github.com/chh-ay/sheetwrite/pull/1028) [`3c46f4c`](https://github.com/chh-ay/sheetwrite/commit/3c46f4ca1a29c0b453c61c1d380cd76169ff57c1) Thanks [@chh-ay](https://github.com/chh-ay)! - The keyboard can always leave the grid. Tab and Shift+Tab still move between cells, as in Excel, and Excel's own way out now works:
  
  - F6 and Shift+F6 move to the next or previous part of the window. In the spreadsheet shell the parts are the ribbon or toolbar, the formula bar, the sheet, the sheet tabs and the status bar, in a cycle. A grid on its own moves the focus to the page's next or previous control.
  - Escape then Tab or Shift+Tab, when no cell is being edited, moves the focus to the page's next or previous control.
  - The grid's host gets an `aria-description` that names these keys once, when the focus enters the grid. A host that sets its own keeps it.
  - The Keyboard shortcuts panel says that F6 and Shift+F6 always move the focus, and refuses them as a command's keys.

- [#315](https://github.com/chh-ay/sheetwrite/pull/315) [`cc9a143`](https://github.com/chh-ay/sheetwrite/commit/cc9a1430bea2f7e1bfdf56f883612c4aacdad42b) Thanks [@chh-ay](https://github.com/chh-ay)! - **Behaviour change:** `grid.destroy()` stops the grid's running work, and nothing of a destroyed grid or shell runs later.
  
  - `grid.summarizeSelection()` rejects with an `AbortError` when the grid is destroyed while it runs, or when it is called on a destroyed grid. Before, it kept reading the freed store. Its pause timer is cleared when it is aborted.
  - A clipboard action that a newer action of the same kind replaces (a second paste while the first one reads the clipboard; a copy or cut while another one writes) resolves `"empty"` and does not change the grid. A cut that the grid's destroy interrupts keeps its source cells. The actions still never reject.
  - After destroy, no timer, animation frame, document or window listener, observer or download object URL of the grid, its ribbon or toolbar, find bar, side panel, auto-fit, export or action alerts stays: an export's object URL is revoked at once. An XLSX export that runs at destroy is aborted and downloads nothing.
  - A ribbon, toolbar, find bar or panel chunk that loads after destroy (or after the chrome is rebuilt) does nothing, also in `createSpreadsheetShell`.
  - An open field menu in the pivot panel stops listening on the document when the panel closes.
  - An abort is never shown as an error alert.
  
  **Upgrade checklist:** if you call `summarizeSelection()` and can destroy the grid while it runs, handle the `AbortError` rejection as you handle your own signal's abort.
  
  Ribbon and toolbar popups ignore a late resize event when they were placed after the resize. A later change to the viewport or the trigger position still closes them.

- [#865](https://github.com/chh-ay/sheetwrite/pull/865) [`f86c489`](https://github.com/chh-ay/sheetwrite/commit/f86c4894029f64a589357c9a9b6085f1083d7aba) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.sheetRowOf(viewRow)` and `grid.viewRowOf(sheetRow)` map between the view rows that selections, `scrollToCell` and selection events use and the sheet rows of A1 references and the row headers. The two differ while a filter, hidden rows or a view sort change which rows show. Both take constant time; `viewRowOf` returns `null` for a row the view hides.

- [#313](https://github.com/chh-ay/sheetwrite/pull/313) [`3c57cb9`](https://github.com/chh-ay/sheetwrite/commit/3c57cb9e038c94cd17c7fac9a7fff2d01344b03e) Thanks [@chh-ay](https://github.com/chh-ay)! - New `grid.trimMemory()` gives back the memory that an open grid can build again: decoded cell strings, rendered number text, compiled number formats, text measurement and unused overlay nodes, in the grid and in its worker renderer. Document data, undo history and the visible output do not change; the next frame builds only what it paints. Call it on a memory signal or when the page goes to the background. The number format caches are shared by all grids on the page, so a trim drops them for every grid. It does nothing after `destroy()`, and it does not shrink WebAssembly memory (use `releaseEngineMemory()` for that).
  
  The find bar code is now in its own chunk. The grid loads it and builds the find bar DOM when the find bar first opens, not when the grid is created. A grid that never opens the find bar does not download its code and has no `.sheetwrite-find` element. The first Ctrl+F, Ctrl+H or `grid.actions.find()` shows the bar after its chunk loads.
  
  Upgrade checklist:
  
  - If your code or tests look for `.sheetwrite-find` before the find bar opens, open it first with `grid.actions.find()` or Ctrl+F, then wait for the element to appear.
  - If your bundler setup lists the grid's lazy chunks (as for the ribbon and the panels), expect one more chunk for the find bar.

- [#365](https://github.com/chh-ay/sheetwrite/pull/365) [`3890a7a`](https://github.com/chh-ay/sheetwrite/commit/3890a7abdc2ce352119ef73cd62e4782206b438a) Thanks [@chh-ay](https://github.com/chh-ay)! - Add an opt-in version history archive ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). Import `HistoryArchive` and `MemoryHistoryStorage` from the new `@sheetwrite/core/history` entrypoint, and `IndexedDbHistoryStorage` from `@sheetwrite/core/browser/history`. The archive stores a checkpoint plus the committed document operations since it. Checkpoints are content-addressed chunks: one record per sheet, fixed 16-row by 4-column cell pages and separate metadata blocks, so a new checkpoint stores only the chunks that changed. Named and automatic versions record their author and time. `readVersion` rebuilds a version in a disposable store. Hosts keep history in their own backend through the four-method `HistoryStorageAdapter` (`put`, `get`, `list`, `prune`), with atomic publication, reference-counted pruning and byte ceilings. A grid that does not import these entrypoints loads no history code, timers, storage requests or arrays. New `SheetwriteErrorCode` values: `invalid-history`, `capacity` and `integrity`; new `SheetwriteErrorOperation` value: `history`.

- [#386](https://github.com/chh-ay/sheetwrite/pull/386) [`c0b2ac0`](https://github.com/chh-ay/sheetwrite/commit/c0b2ac0ee506b2ff4e57ae6012da0cbaaf6ceb1c) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history records who made each change ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). `SyncCoordinatorOptions.authorId` puts the editor's authenticated ID on each new `PendingCommit` (`authorId`), and `IndexedDbPendingCommitStorage` stores it, so a commit restored after a reload keeps its author. `VersionedOperation` gains `authorId` and `committedAt`; `SyncCoordinator` validates them, keeps them on `remote-applied` events and rejects an atomic batch whose members name different authors. `MemoryPersistenceAdapter.recordHistory(documentId, journal)` records each commit in a `CommitJournal` as the last step of the commit: when the journal rejects, the commit is not applied, published or acknowledged. `HistoryArchive` implements `CommitJournal`, and `HistoryArchive.record` takes the root type `CommittedTransaction`.

- [#405](https://github.com/chh-ay/sheetwrite/pull/405) [`4727a3d`](https://github.com/chh-ay/sheetwrite/commit/4727a3de909c0645d11a0dc74196fecfea68008c) Thanks [@chh-ay](https://github.com/chh-ay)! - Compare two history versions ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). `HistoryArchive.diffVersions({ from, to, cursor, maxEntries, signal, kernel })` from `@sheetwrite/core/history` returns one page of at most 1,000 changes: changed cells as typed columns (`HistoryDiffCells`: sheet, row, column, earlier position, `HistoryDiffFlag` bits and last writer), the before and after of each cell (`HistoryDiffDetail`), sheets added, removed or changed outside their cells (`HistoryDiffSheet`), changed workbook fields and a `cursor` for the next page. Sources and styles are compared by content, not calculated values. Rows and columns are aligned through the structural operations of the log, and each change names the last person whose write reached the cell. The comparison runs in a separate history-only WASM kernel, `@sheetwrite/wasm/history` (16.6 KB gzip, no formula engine), that loads on the first diff; the default and full engines do not change. `HistoryVersion.checkpoints` and `HistoryHead.checkpoints` list the checkpoints made since the previous marker, so the log between two retained versions stays readable.

- [#421](https://github.com/chh-ay/sheetwrite/pull/421) [`3310e7e`](https://github.com/chh-ay/sheetwrite/commit/3310e7eeb14684e1386903d1462b3eb977b84106) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history panel ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). `createHistoryCommands({ archive, authorId, sync, authorName })` from `@sheetwrite/core/history` returns the `GridConfig.history` capability that shows Review › Version History and Save Version in the full ribbon, the compact ribbon and the toolbar (`GridActions.versionHistory`, `GridActions.saveVersion`, and command states of the same names). The panel loads as a separate chunk on the first command. It saves named versions after pending changes are committed, lists versions with authors, compares a version with a later one or with the current committed document page by page, opens a read-only preview, and restores the workbook, one sheet or a range after a confirmation. `HistoryArchive.diffVersions` accepts `to: "head"`, and a reader lease can name `"head"`.

- [#1093](https://github.com/chh-ay/sheetwrite/pull/1093) [`5278c65`](https://github.com/chh-ay/sheetwrite/commit/5278c6506b94c8b7ae4c0d5a276f112936a40821) Thanks [@chh-ay](https://github.com/chh-ay)! - `HistoryArchive` keeps the last version that `readVersion` or `restoreVersion` rebuilt, so the version history panel's select, compare and restore rebuild the selected version once instead of three times. A moved head is never reused, also when another tab moved it. `HistoryArchive.releaseMemory()` frees the kept version; the panel calls it when it closes and when its grid trims memory, through the new optional `GridPanel.trimMemory()` that `Grid.trimMemory()` calls on the open panel. `HistoryPanelArchive` gets the matching optional `releaseMemory()`.

- [#1126](https://github.com/chh-ay/sheetwrite/pull/1126) [`db81bee`](https://github.com/chh-ay/sheetwrite/commit/db81beeefd3bcac3f542cd86773bb5e2a20e3ec8) Thanks [@chh-ay](https://github.com/chh-ay)! - `HistoryArchive.restoreVersion` compares the live cells with the version's and rewrites only the rows that differ, so restoring a version after a few edits is faster and makes a smaller undo step and synchronized transaction. When a sheet changes shape, the whole scope is rewritten as before. `HistoryRestoreOptions` gains `kernel`, where the history kernel's WASM comes from, as `HistoryDiffRequest.kernel`.

- [#390](https://github.com/chh-ay/sheetwrite/pull/390) [`19fd4b5`](https://github.com/chh-ay/sheetwrite/commit/19fd4b541cbdc6343513c21f8c16b05e0efdea10) Thanks [@chh-ay](https://github.com/chh-ay)! - Restore a history version on a live grid ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). `HistoryArchive.restoreVersion(grid, versionId, scope, { sync, signal })` from `@sheetwrite/core/history` restores the whole workbook, one sheet or one range (`HistoryRestoreScope`) as one undoable change: one undo step, one `change` event with `commitReason: "restore"` and, with `sync`, one synchronized transaction, sent as an atomic batch when it needs more than one server version. A sheet keeps its ID and is resized in place at its end; a reference into removed rows or columns becomes `#REF!` and comes back on undo. Retained OOXML parts (`xlsxSource`) are not restored, as with undo. A shared document must be idle to restore; the pending commit carries `PendingCommit.restore` (`RestoreProvenance`), is never rebased, and on conflict `SyncCoordinator.recoverConflict()` returns `reload-required` with reason `restore`. A range that cuts a merged cell or hyperlink rejects with the new `HistoryError` code `invalid-scope`.
  
  Removed: `RevisionCoordinator`, `RevisionAdapter`, `RevisionCoordinatorOptions`, `RevisionCoordinatorEvent`, `RevisionSummary`, `RevisionRestoreRequest` and `RevisionRestoreResponse`; use `HistoryArchive.listVersions`, `HistoryArchive.readVersion` and `HistoryArchive.restoreVersion` with a `HistoryStorageAdapter` instead.
  
  Removed: the `revision-failed` error code and the `revision` error operation; history failures use `HistoryError` codes instead.

- [#378](https://github.com/chh-ay/sheetwrite/pull/378) [`01b8d72`](https://github.com/chh-ay/sheetwrite/commit/01b8d729b92351e46e3f343aa08ca33604ef3284) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort cells in place, as Excel does. `store.sortRange(range, keys, { hasHeader })` moves the rows of a range in one undoable, synced transaction with the new `permuteRows` document operation and the new `"sort"` commit reason.
  
  - Values, formulas, cell styles, notes and one-row hyperlinks move with their row. Row heights, hidden rows, conditional formats, validation rules and protected ranges keep their addresses.
  - A formula in a moved row is adjusted for the move of its own row: relative row references without a sheet name move with the row; absolute rows and references with a sheet name stay. Formulas elsewhere keep their references and read the new values.
  - Hidden and filtered-out rows keep their place. Identically sized merged cells sort as whole records; other merged layouts reject the sort. A spill range that the sort would move only in part rejects the sort. A sort in a table must cover its whole body.
  - The operation carries the row order (one `u32` per row, base64), so every collaborator applies the same order. A concurrent edit inside the sorted range is a rebase conflict. Undo applies the inverse order and restores formulas whose adjusted references left the sheet.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert and Delete (Ctrl++ and Ctrl+-) can shift cells, as in Excel.
  
  - The dialog's Shift cells right and Shift cells down (left and up on delete) work, and it starts on them as Excel does: down (up) for a wide range, right (left) for a tall one.
  - The cells after the range in its columns (rows) move with their formats, notes, links, merged cells, validation and conditional-format rules. Formulas, defined names and charts that refer to them follow by Excel's rule for inserted and deleted cells: a range in those columns grows or shrinks, and a reference to a deleted cell becomes `#REF!`. One undo puts everything back.
  - An insert that would push cells that are not blank off the sheet does nothing and says so, and so does a shift that a table, PivotTable or merged cell is in the way of.
  - `grid.actions.insertCells` and `deleteCells` take `shift: "right" | "down"` to shift without the dialog. The `moveCells` operation takes `shift: true` for this; the engine's `moveCells`, `moveCellsLosses` and `moveFormulaCells` take a last `shift` argument.

- [#294](https://github.com/chh-ay/sheetwrite/pull/294) [`f1609ee`](https://github.com/chh-ay/sheetwrite/commit/f1609ee5e6ffb6a77226780a94827e2fcc493ec5) Thanks [@chh-ay](https://github.com/chh-ay)! - **Behaviour change:** XLSX and CSV/TSV aborts reject with `signal.reason`, not with a `SheetwriteError` that has `code: "aborted"`.
  
  - `fromXlsxWorkbook`, `fromXlsxWorkbookFile`, `fromXlsxTable`, `toXlsxWorkbook`, `toXlsxTable`, their streams, `buildXlsxModel`, and the CSV/TSV parse and export functions reject, throw or error with `signal.reason` after the signal fires. An abort is not a failure, so it is never a `SheetwriteError`.
  - `parseCsv`, `parseTsv` and `fromCsv` now check `signal` too: before the scan and once per 1,024 records.
  - The XLSX codec checks the signal once per ZIP entry, worksheet and chunk of cells, also while it builds the snapshot. An aborted import keeps no partial snapshot.
  
  **Upgrade checklist:** if your code tells an aborted XLSX or CSV/TSV call apart with `error.code === "aborted"`, check `signal.aborted` (or `error === signal.reason`) instead. Persistence and IndexedDB storage still use `code: "aborted"`.
  
  Changed: aborted XLSX and CSV/TSV calls reject with `signal.reason`, not a `SheetwriteError` with code `aborted`; check `signal.aborted` instead.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Users can change the grid's keys in a Keyboard shortcuts panel ([#802](https://github.com/chh-ay/sheetwrite/issues/802)). Excel's keys stay the defaults.
  
  - `config.keyboardSettings: true` turns the panel on. It opens from File › Options › Keyboard Shortcuts in the ribbon, from a gear in the compact ribbon, and from `grid.openKeyboardSettings()`. Its code loads on first use.
  - The user searches commands by name or keys, or presses keys to find the command that owns them. Each row shows the keys beside Excel's default.
  - The user records new keys, swaps or replaces keys another command owns, and resets one command or all of them. Undo reverts the last change, and Export and Import move the bindings as JSON. Each change applies at once.
  - Keys that type, move in the sheet, or never reach the page are refused with the reason. Examples: Ctrl+W in Chrome, and ⌘⇧3 on a Mac.
  - The grid emits `key-bindings-change` with the bindings that differ from Excel's. The host stores them and passes them back through `config.keyboard.bindings`. The adapters forward the event as `onKeyBindingsChange` in React and Svelte, and as `@key-bindings-change` in Vue.
  - `keyboardSettings: { locked: [...] }` shows commands read-only. New types: `KeyBindings` and `KeyboardSettingsOptions`.

- [#910](https://github.com/chh-ay/sheetwrite/pull/910) [`681b811`](https://github.com/chh-ay/sheetwrite/commit/681b81171277262a28ecca611fe0e0e9e3528036) Thanks [@chh-ay](https://github.com/chh-ay)! - Find with Look in: Notes and the Replace all preview match Excel's wildcards in time linear in the text. They used a regular expression that backtracks, so crafted cell or note text could make `a*b` take seconds per cell. Text past a step budget, far beyond Excel's cell length, does not match.
  
  - The find bar plans the Replace all preview once typing pauses, not on every key.
  - `grid.previewReplaceAll(replacement, limit?)` returns a `ReplacePreview`: the first `limit` changes (1,000 by default), the `total` Replace all makes and how many of them rewrite a `formulas`. The preview lists the first 1,000 and says how many there are in all.

- [#719](https://github.com/chh-ay/sheetwrite/pull/719) [`3f52cfc`](https://github.com/chh-ay/sheetwrite/commit/3f52cfc5a3eea8ab2d9bee8a9e9d27f09997b25c) Thanks [@chh-ay](https://github.com/chh-ay)! - A dense sheet that would pass the workbook's dense-cell limit now continues in local pages instead of refusing the edit: the engine moves its cells into pages that are never evicted and always loaded, and the sheet still behaves as a dense sheet. A snapshot that places sheets past `maxDenseCells` loads them the same way. Local sheets share a new workbook-wide limit, `maxLocalPagedCells` (20,000,000 cells by default); an insert past it is rejected with a `local-paged-cells` resource-limit issue, which replaces `dense-cells`. The store gives `maxDenseCells` and `maxLocalPagedCells` to the engine, capped at its ceilings of 5,000,000 and 20,000,000, so core and engine place and refuse sheets the same way. With the default limits an untrusted dense-storage snapshot can now make the engine hold up to 25,000,000 cells instead of 5,000,000; `maxLocalPagedCells: 0` keeps the old ceiling. Releasing engine memory now also returns paged pages that evictions, row deletes or a shrinking local sheet left free.

- [#477](https://github.com/chh-ay/sheetwrite/pull/477) [`3ef2323`](https://github.com/chh-ay/sheetwrite/commit/3ef2323d90d26e6f2be276b4ad799259ccb7b45f) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures can use `CALCULATE(expression, filter, …)` to evaluate an expression in a changed filter context ([#230](https://github.com/chh-ay/sheetwrite/issues/230)).
  
  - A filter compares one model column with a value (`Customers[Region]="West"`, `Orders[Month]>=3`) and replaces the cell's row items, column items and report filter on that column, or is `ALL(Table[Column])` and removes them. Filters on other columns stay, and filters still flow from the one side to the many side only.
  - Other filters (`ALL(Table)`, `FILTER`, a comparison of two columns) and a `CALCULATE` inside another show `#VALUE!`. In cell formulas `CALCULATE` and `ALL` stay unknown functions (`#NAME?`), as in Excel.

- [#485](https://github.com/chh-ay/sheetwrite/pull/485) [`969dc82`](https://github.com/chh-ay/sheetwrite/commit/969dc8211886ca106bac441ff5f8e6a6254fcbdd) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts over a pivot can plot only some of its values, measures included ([#230](https://github.com/chh-ay/sheetwrite/issues/230)).
  
  - New `ChartDefinition.pivotValues`: the positions in the pivot's `values` that a chart over a pivot plots. Absent plots every value field.
  - The Chart panel shows a **Values** section for a chart over a pivot, listing the pivot's value fields with measures next to fields. Each change is one undo step, and at least one value stays plotted.

- [#458](https://github.com/chh-ay/sheetwrite/pull/458) [`17664a9`](https://github.com/chh-ay/sheetwrite/commit/17664a95da5d137a5e0863f9434ffa5d6ccbc771) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures read related tables, refer to other measures, and follow renames ([#230](https://github.com/chh-ay/sheetwrite/issues/230)).
  
  - A measure reads qualified columns of any model table. Another table than the pivot's base sees its rows that match the cell's row items, column items and report filters on the fields it reaches through many-to-one relationships; other fields put no condition on it, so filters flow from the one side to the many side only.
  - `[Name]` in a measure formula refers to another measure, ignoring case. An unknown name shows `#REF!`; measures that refer to each other in a cycle show `#VALUE!`.
  - Renaming a table or a table column with `updateTable` rewrites the measure formulas that name it, and renaming a measure with `setMeasure` rewrites the `[Name]` references to it, within the same undo step. `rebaseDocumentOperations` reports a pending `setMeasure` and a concurrent `updateTable` that renames the table or its columns as an `overlapping-edit` conflict, in either order, so collaborating peers reload and converge on the renamed formulas.
  - New engine function `renameStructuredReference(source, table, column, to)` renames a table (empty `column`) or a table column in the structured references of formula text, keeping the rest of the text.
  - `GETPIVOTDATA` reads measure values by the measure name.

- [#490](https://github.com/chh-ay/sheetwrite/pull/490) [`c4933f9`](https://github.com/chh-ay/sheetwrite/commit/c4933f93d43e82e7613482e80fd8c822ff13fdaa) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures have a command and a panel, and the PivotTable field list lists them ([#230](https://github.com/chh-ay/sheetwrite/issues/230)).
  
  - **Data › Data Tools › Measures** opens the Measures panel. It lists the measures under their home tables, each with a note when its formula does not parse or its table is gone, and has a form to create, edit and remove measures. Each change is one undo step.
  - The PivotTable field list shows the measures a pivot does not use yet under **Measures: Table**, with **Add to Values**. A pivot over one table becomes a model pivot with the same fields when a measure is added.

- [#870](https://github.com/chh-ay/sheetwrite/pull/870) [`332deb6`](https://github.com/chh-ay/sheetwrite/commit/332deb6ae741a360c5b2446f5ec112a6d9f38a78) Thanks [@chh-ay](https://github.com/chh-ay)! - The merge warning names the values a merge would discard and their cells. After Excel's text it lists them in reading order, as the cells show them: "These values will be discarded: C2: 'Avery', B3: 'South', C3: 12." It lists the first five and counts the rest ("and 7 more"). Excel's warning does not say which values or how many, so a user could lose values in cells out of view. The buttons and keys are unchanged: Enter is OK, Escape is Cancel, and OK keeps the upper-left value.

- [#406](https://github.com/chh-ay/sheetwrite/pull/406) [`b0668a3`](https://github.com/chh-ay/sheetwrite/commit/b0668a31e8074c494d42889ed0d078683d0f89c5) Thanks [@chh-ay](https://github.com/chh-ay)! - The pivot field list shows the columns of related tables ([#229](https://github.com/chh-ay/sheetwrite/issues/229)). A pivot over a table gets one **Related** section for each table that its table reaches through relationships. Adding a related column turns the table source into a model source in the same undo step, and keeps the indices of the fields in use. Related fields show their table name, for example `Customers › Region`.

- [#419](https://github.com/chh-ay/sheetwrite/pull/419) [`444420c`](https://github.com/chh-ay/sheetwrite/commit/444420ccc6c529d21c9712ef6c2a55d10f7b61e7) Thanks [@chh-ay](https://github.com/chh-ay)! - Add measures to the workbook data model: formulas over model columns, calculated in the filter context of each pivot cell ([#230](https://github.com/chh-ay/sheetwrite/issues/230)).
  
  - New type `Measure` (`id`, `name`, home `table`, `formula`) saved in `workbook.dataModel.measures`, and `MeasureStatus`.
  - New document operations `setMeasure` and `removeMeasure`, and the store methods `getMeasures()`, `setMeasure()`, `removeMeasure()` and `getMeasureStatus()`. Each change is one undo step and is saved, synchronized and restored from version history. Measure names are unique ignoring case and differ from the column names of their home table. `getMeasureStatus()` checks the home table and the formula syntax on every engine.
  - `PivotValueField` has a second form, `{ measure, name? }`, for pivots with a model source. Each value cell, subtotal and grand total evaluates the measure over the base rows that the cell's row items, column items and report filters select, so totals are not sums of the cells above them.
  - A measure reads qualified columns of the pivot's base table, such as `=SUM(Sales[Amount])/SUM(Sales[Qty])`, with any worksheet function. A formula that does not parse shows `#NAME?` in its cells, a missing table or column `#REF!`, and a cell reference or another table's column `#VALUE!`. A removed measure shows `#REF!` at the pivot anchor until undo restores it.
  - The full engine receives measures in the `setRelationships` payload, as records `[id, homeTable, formula, "", name]`, and keeps no measure state between recomputes: each update groups the base rows by output cell with one counting pass per pair of axis depths and binds each cell's rows to the formula. The default engine keeps and synchronizes measures without computing them.
  - `RowBridgeMetadataDelta.metadata` has the new value `"measure"`.
  - Measures and pivots that use them are kept in Sheetwrite metadata on XLSX export, as model pivots are, because Excel keeps measures in its data model part.

- [#388](https://github.com/chh-ay/sheetwrite/pull/388) [`b549147`](https://github.com/chh-ay/sheetwrite/commit/b549147b27a46393ececb62accbac54a8ca0d5a6) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables can use fields from related tables ([#229](https://github.com/chh-ay/sheetwrite/issues/229)).
  
  - New pivot source `{ model: { table, fields } }`. `table` is the base (many-side) table; each field names a table and column by stable IDs. A field's table must be the base table or a table that the base reaches through many-to-one relationships.
  - The output equals a pivot over the lookup-flattened table: an unmatched or blank key gives a blank related value, and an error in a many-side key carries that error. A duplicate one-side key or a key type mismatch shows `#VALUE!`; a missing table, column or relationship shows `#REF!`.
  - The full engine reads related values through sorted key indexes built for each pivot rebuild, and keeps no index or row map between recomputes. An edit in a related table rebuilds the pivot.
  - XLSX export keeps a model pivot in Sheetwrite metadata and warns, because Excel needs a data-model binary for it.

- [#608](https://github.com/chh-ay/sheetwrite/pull/608) [`664609d`](https://github.com/chh-ay/sheetwrite/commit/664609d6e9cc6f139af51d65d14819861c820987) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Alt+Enter line breaks and growing multi-line fields to the cell editor and formula bar, with formula help across lines.

- [#935](https://github.com/chh-ay/sheetwrite/pull/935) [`b360e7d`](https://github.com/chh-ay/sheetwrite/commit/b360e7d7ed997aba40c9879ddc063c91a2cd40cd) Thanks [@chh-ay](https://github.com/chh-ay)! - The Name Box goes to a cell on a row a filter or Hide Rows hides, as Excel's does. Before, it refused the cell. The cell becomes the active cell without a selection on screen. The formula bar shows it, and typing or F2 edits it there. Copy and Cut take it, and Delete clears it. A grid without the shell's formula bar does not edit it from the keyboard. Up, Down, Enter and Shift+Enter go to the nearest row that shows; Left, Right and Tab stay on its row. Once a filter change shows the row, the cell is selected.
  
  New `Grid` methods: `goToCell(addr)` makes a sheet cell the active cell, shown or hidden. `getActiveSheetCell()` returns the active cell in sheet rows. `getActiveCellInput()` returns its editable snapshot. While a hidden cell is active, the `selection` event reports `selection: null` and names the cell in `sheetFocus`.

- [#866](https://github.com/chh-ay/sheetwrite/pull/866) [`fa0be6d`](https://github.com/chh-ay/sheetwrite/commit/fa0be6df09faaabb22493cd0515822afd85dba03) Thanks [@chh-ay](https://github.com/chh-ay)! - New sheets follow Excel.
  
  - The tab bar's add button (+) adds the sheet after the active one, and its name is `Sheet` and the next free number, with no space: `Sheet4` beside three sheets. The sheet menu's Insert and Insert › PivotTable on a new sheet use the same name.
  - A sheet from the add button, Insert or Shift+F11 is an empty sheet with columns A to Z and 1,000 rows, as a new pivot sheet already was, instead of one column and 100 rows.
  - A sheet added or loaded after the grid was created fills the grid's width with empty columns, as the first sheets do. Before, `addSheet` without `columns` showed one column and nothing beside it.
  - Shift+F11 inserts an empty sheet before the active one and makes it active, as in Excel. It is the new rebindable keyboard action `insertSheet`. A host binding that already uses Shift+F11 now raises `shortcut-conflict`.

- [#287](https://github.com/chh-ay/sheetwrite/pull/287) [`dd153bb`](https://github.com/chh-ay/sheetwrite/commit/dd153bb24808b011b90c48cf8d3061a743b7d0e6) Thanks [@chh-ay](https://github.com/chh-ay)! - The toolbar, the full ribbon and a new compact ribbon render one command model. They show the same commands, glyphs, enabled and pressed state, accessible names and keyboard behavior.
  
  - The compact ribbon shows a tab's commands on one row. Set `config.ribbon` to `{ mode: "compact" }`, or to `{ mode: "auto", compactWidth }` to use compact below a width (default 768 px). The **Compact** button beside the tab list switches layout.
  - The toolbar shows the ribbon's commands on one row. Commands that do not fit move into a **More commands** popup. Font Color and Fill Color are palettes, and Borders, Clear and Merge & Center are menus, as in the ribbon.
  - The `GridConfig` command flags (`bold`, `sort`, `export` and the others, typed as `CommandFlags`) now choose commands in the ribbon too. `export: true` adds an Export group with Export CSV and Export XLSX.
  - Every command element has a `data-command` attribute. The old `.sheetwrite-tb-*` classes are gone.
  - The built-in toolbar loads with the ribbon's chunk, so it appears after the grid mounts.
  - The shell toolbar also loads lazily, with its row height reserved. Custom Border, Merge, Unmerge and Clear Formats items keep their one-click behavior.
  
  Removed: the `.sheetwrite-tb-*` toolbar classes; use the `data-command` attribute instead.

- [#885](https://github.com/chh-ay/sheetwrite/pull/885) [`6fd876c`](https://github.com/chh-ay/sheetwrite/commit/6fd876c8fe621decce3bc641e9f04dbfc85be3f1) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste Special, as in Excel: Ctrl+Alt+V (Ctrl+Cmd+V on a Mac), Home › Paste › Paste Special… and the context menu open its dialog, with every Paste choice (All, Formulas, Values, Formats, Comments and Notes, Validation, All using Source theme, All except borders, Column widths, Formulas and number formats, Values and number formats, All merging conditional formats), Operation (None, Add, Subtract, Multiply, Divide), Skip blanks, Transpose and Paste Link, each with its letter key. Home › Paste and the context menu's Paste Options row offer Values, Formulas, Formatting, Transpose and Paste Link in one click. New `grid.actions.pasteSpecial(options)`, keyboard action `pasteSpecial`, context-menu actions `pasteValues`, `pasteFormulas`, `pasteFormatting`, `pasteTranspose`, `pasteLink` and `pasteSpecial`, `ContextMenuItem.inline` for a row of icon buttons, and six glyphs. A paste of cells copied in the same grid now also brings their notes and conditional formats, as Excel's Paste does.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A paste works as Excel's does with data validation: the pasted values land unchecked, and the cells the paste covers take the copied cells' rules in place of their own, as one undoable step. Before, a paste kept the target's rules and silently refused each value a rule rejected. Paste Values and a paste from outside the grid keep the target's rules. The store no longer checks validation for a commit with the `"paste"` reason.
  
  New `GridConfig.paste.keepValidation`: a paste keeps the target cells' rules instead. A value a `reject` rule refuses is not pasted, a value a `warn` rule refuses lands, and the status bar names both kinds of cell, such as "3 cells refused: B4, B7, B9.", with a Select them button.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Alt+Down on a cell opens Excel's Pick From Drop-down List: the distinct text entries above and below the cell in its column, sorted, in a list under the cell. Arrow keys and typing move in it, Enter or a click puts the entry in the cell, and Escape closes it. The cell's context menu has **Pick from drop-down list…** (the new `pickFromList` action), and `grid.actions.pickFromList()` opens it from code.

- [#460](https://github.com/chh-ay/sheetwrite/pull/460) [`d83d1bc`](https://github.com/chh-ay/sheetwrite/commit/d83d1bc1c43941523448322e04de2f190ca4d9e7) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot value fields get a number format (`PivotValueField.numberFormat`), as Excel's Value Field Settings › Number Format. The grid paints it on the field's value cells, subtotals and grand totals included, and dashboards show it. The field list has **Number Format…** in each value field's actions menu. A new value field stays General, as in Excel. XLSX export writes it as the `dataField` `numFmtId`, and import reads it.

- [#394](https://github.com/chh-ay/sheetwrite/pull/394) [`2251d6e`](https://github.com/chh-ay/sheetwrite/commit/2251d6eab0951e556c13fa9a5c8bf1639608dd0d) Thanks [@chh-ay](https://github.com/chh-ay)! - Write saved queries to XLSX as Power Query M and read them back. Pass
  `powerQuery: await loadPowerQueryCodec()` to `toXlsxWorkbook` and
  `fromXlsxWorkbook`. Export writes a DataMashup part, plus a workbook connection
  and a query table for each output table. Import parses supported M members into
  saved queries and never evaluates M. Other members stay in the kept part and are
  reported with a new `query-loss` warning. Without a codec, a kept DataMashup is
  written back only while the saved queries are unchanged since import.

- [#417](https://github.com/chh-ay/sheetwrite/pull/417) [`1d49097`](https://github.com/chh-ay/sheetwrite/commit/1d49097901768723e2bd0e880ee0e33256e0a958) Thanks [@chh-ay](https://github.com/chh-ay)! - Add the Data › Get Data, Refresh All and Queries & Connections commands to the
  ribbon, the compact ribbon and the toolbar. `createQuerySession` shows them
  through `registerQueryCommands`, and `dispose` removes them. Refresh All
  cancels a running refresh when pressed again. The Queries & Connections panel
  loads as its own chunk; it edits the source, output table and supported steps
  as short text lines and saves through the engine check. XLSX import with a
  Power Query codec records unsupported members on the kept DataMashup graph
  (`XlsxSourceGraph.unsupportedQueries`), and the panel lists them read-only.

- [#373](https://github.com/chh-ay/sheetwrite/pull/373) [`d0b34a7`](https://github.com/chh-ay/sheetwrite/commit/d0b34a770f74e2f42ab4bf67b3a9387b158537bf) Thanks [@chh-ay](https://github.com/chh-ay)! - Check the keys of table relationships in the full engine ([#229](https://github.com/chh-ay/sheetwrite/issues/229)).
  
  - New `SheetwriteStore.getRelationshipStatus(id)` returns a `RelationshipStatus`: `ok` with the count of unmatched many-side keys, `missingTable`, `missingColumn`, `typeMismatch` (side and row), `duplicateKey` (both one-side rows), or `unavailable` on the default engine and for an unknown ID.
  - Keys match as pivot group keys do: numbers by value and text without case. A blank key matches nothing. The one-side keys must be unique, and both columns must hold only numbers or only text.
  - The engine checks keys with a sorted index of the one-side keys: one sort, then one binary search per many-side key. It builds the index for each check and keeps nothing between checks, so a workbook with relationships holds only their IDs in the engine.

- [#295](https://github.com/chh-ay/sheetwrite/pull/295) [`9ef07fe`](https://github.com/chh-ay/sheetwrite/commit/9ef07fea96dd5491352ad9ffe54aa5270dc61ff1) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon and the toolbar get **Formulas › Insert Function** for custom functions, 16 new glyphs for the 0.7 features, a tab row that scrolls when it is narrow, and new group dividers.
  
  - **Insert Function** lists the functions registered with `registerFunction` (full engine), each with its signature and description as the tooltip. Picking one starts `=NAME(` in the focus cell's editor. The Formulas tab, and the command in the toolbar, show only while the store has a registered function.
  - New glyphs: `insertFunction`, `defineName`, `nameManager`, `explainFormula`, `getData`, `refreshAll`, `queries`, `editLinks`, `relationships`, `dataModel`, `measure`, `dashboard`, `slicer`, `kpiCard`, `versionHistory` and `saveVersion`. `ICON_NAMES`, `IconName` and `@sheetwrite/core/icons.json` list them. They take new rows on the sheet; no published glyph moves, so a replacement sheet drawn for 0.6 still lines up.
  - When the tabs do not fit, the tab row scrolls sideways instead of running under the **Compact** button. Focusing a tab with the keyboard scrolls it into view.
  - The divider between ribbon groups stops short of the panel edges, so each group label reads as the caption of its controls.

- [#363](https://github.com/chh-ay/sheetwrite/pull/363) [`72fb51c`](https://github.com/chh-ay/sheetwrite/commit/72fb51c15c49a625e726d8f110e48dfdedd0d7ef) Thanks [@chh-ay](https://github.com/chh-ay)! - Add File › Import XLSX when a workbook backend is registered. The command opens a native file picker and replaces the workbook without recreating the grid or its chrome.
  
  Add `grid.importWorkbook(snapshotOrLoader, { signal? })`. A new import aborts the previous loader. Parsing and validation finish before replacement, so failure keeps the old document and undo history. Successful import frees old document resources and clears undo and redo, like Excel Open. Import is blocked for attached collaboration sessions, injected stores and datasource-backed grids.
  
  Keep the optional XLSX registration bridge separate from CSV code. Core does not ship an XLSX codec.

- [#383](https://github.com/chh-ay/sheetwrite/pull/383) [`5e9ba79`](https://github.com/chh-ay/sheetwrite/commit/5e9ba79d2fc0eb562fde68a2261f3633d678bd3a) Thanks [@chh-ay](https://github.com/chh-ay)! - Save refreshable queries in the workbook. `workbook.queries` holds each query's
  source, steps and output table. The undoable, synced `setQuery` and `removeQuery`
  operations change them. `createQuerySession(grid, { fetchSource })` checks
  definitions in the query engine. It refreshes one query, or all queries, as one
  undoable transaction that writes the output tables. Sources load only through the
  host callback. CSV records with fewer fields than the declared columns have null
  in the missing columns, and extra fields are ignored, as in Power Query's
  `Csv.Document`.

- [#1145](https://github.com/chh-ay/sheetwrite/pull/1145) [`696d772`](https://github.com/chh-ay/sheetwrite/commit/696d772d20bea746a53798fe140deac2fefe3f6b) Thanks [@chh-ay](https://github.com/chh-ay)! - `@sheetwrite/core/testing` exports the `ShownSuggestion` type: what `shownSuggestion()` returns and `GhostOnScreen.shown` holds, the suggestion's text and the function list entry it starts with. It used to stay unexported because its API page would have shared an address with the `shownSuggestion` page.

- [#475](https://github.com/chh-ay/sheetwrite/pull/475) [`1c41081`](https://github.com/chh-ay/sheetwrite/commit/1c410818c95bf1f27ed5fa3744e580cf7c9bc7b5) Thanks [@chh-ay](https://github.com/chh-ay)! - Slicers mark values with no data, as Excel does ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). A slicer dims each value that no row has under the other slicers; `itemsWithNoData: "hide"` hides those values and `"show"` shows every value plainly, matching Excel's slicer settings. The engine computes this in the normal pivot pass, with one hidden pivot per slicer.

- [#393](https://github.com/chh-ay/sheetwrite/pull/393) [`b7cef92`](https://github.com/chh-ay/sheetwrite/commit/b7cef927b5223a57f2f5fd08d1a4b4749f0fa31a) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort commands rewrite the cells, as Excel does; the view sort stays as an option.
  
  - Sort A to Z and Sort Z to A (ribbon, compact ribbon, toolbar and the column context menu) and `grid.sortBy(col, ascending)` run Excel's quick sort: they sort the cells of the table body that holds the focus cell, or else the selected range, or else the current region around the focus cell. A first row of text over other values stays as a header. One undo restores the cells.
  - Data › Custom Sort opens the Sort panel: a range, "My data has headers", up to 64 sort levels, and "Sort view only".
  - Sort View A to Z and Sort View Z to A sort the displayed rows without moving cells.
  - New: `grid.sortRange(range, keys, { hasHeader })`, `grid.setViewSort(keys)`, `store.setViewSort(sheet, keys)`, the `sortView` and `customSort` grid actions, the `sortAscending`, `sortDescending`, `sortViewAscending` and `sortViewDescending` context-menu actions, and the `sortCustom` and `sortView` icons.
  
  Breaking changes:
  
  - Changed: `grid.sortBy(col, ascending)` now sorts the cells in place; for the display-only sort, use `grid.setViewSort([{ col, ascending }])` instead.
  - Removed: `store.sortBy(sheet, col, ascending)`; use `store.setViewSort(sheet, [{ col, ascending }])` instead.
  - Removed: `store.sortByMulti(sheet, keys)`; use `store.setViewSort(sheet, keys)` instead.
  - Removed: `grid.setSort(keys)`; use `grid.setViewSort(keys)` instead.
  - Removed: `grid.sortByMulti(keys)`; use `grid.setViewSort(keys)` instead.

- [#398](https://github.com/chh-ay/sheetwrite/pull/398) [`d59c5e6`](https://github.com/chh-ay/sheetwrite/commit/d59c5e693a45fd51392d3f1fa48f91548c4e1b7e) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort round trips with XLSX as in Excel.
  
  - An in-place sort of a table body records the table `sortState` in the same transaction, so Excel shows the sort on the table.
  - An imported worksheet `sortState` is kept as `Sheet.sortState` and written back on export, but no longer applied as a view sort: Excel writes it after a sort whose cells it already moved. A live view sort comes only from Sheetwrite's own metadata.
  - Removed: the "sortState did not cover every Sheetwrite data row" import warning; an imported worksheet `sortState` is now kept whatever rows it covers.
  - On export, a kept worksheet `sortState` that no longer fits the sheet is dropped with an `unsupported-feature` warning.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The status bar names Excel's cell mode at its start: Ready, Enter, Edit, or Point while an arrow key or a click has just picked a reference for a formula. Hosts read the mode with the new `grid.getCellMode()` and hear changes with the new `cell-mode` event; the `CellMode` type lists the modes.

- [#306](https://github.com/chh-ay/sheetwrite/pull/306) [`e0c3655`](https://github.com/chh-ay/sheetwrite/commit/e0c3655b1fec3b8dd5771e234d8280a7bdf9cc4f) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUBTOTAL` and `AGGREGATE` skip hidden rows, as in Excel:
  
  - `SUBTOTAL` accepts codes 101 to 111. All codes skip the rows that a filter hides. Codes 101 to 111 also skip the rows that you hide (`hideRows`) and the rows of a collapsed row group. Before, codes 101 to 111 returned `#VALUE!`.
  - `SUBTOTAL` reads a cell argument, such as `A2` in `=SUBTOTAL(9,A2)`, as a reference: text in the cell is ignored, as in Excel, and the cell's row can be hidden.
  - `SUBTOTAL` skips cells whose formula calls `SUBTOTAL` or `AGGREGATE`, as `AGGREGATE` already did, so a subtotal is not counted two times.
  - `AGGREGATE` options 1, 3, 5 and 7 skip hidden rows. Before, they had no effect.
  - When you hide or show rows, collapse or expand a row group, or change a filter, only the `SUBTOTAL` and `AGGREGATE` formulas that read the sheet calculate again. Core sends the hidden rows of a sheet in one engine call per transaction.
  - New engine export `CellStore.setHiddenRows(sheet, manual, filtered)` sets the hidden rows of a sheet as packed `[first, last]` row ranges. A sheet without hidden rows uses no extra memory.

- [#368](https://github.com/chh-ay/sheetwrite/pull/368) [`97796fe`](https://github.com/chh-ay/sheetwrite/commit/97796fe66ab5551a95b5fea9253e73b08d683646) Thanks [@chh-ay](https://github.com/chh-ay)! - Add a workbook data model: one-to-many relationships between workbook tables, saved in `workbook.dataModel.relationships` ([#229](https://github.com/chh-ay/sheetwrite/issues/229)).
  
  - New types `DataModel`, `TableRelationship` and `TableColumnRef`. A relationship names a many-side (`from`) and a one-side (`to`) column by stable table and column IDs, as Excel's `x15:modelRelationship` does.
  - New document operations `setRelationship` and `removeRelationship`, and the store methods `getRelationships()`, `setRelationship()` and `removeRelationship()`. Each change is one undo step and is saved and synchronized.
  - A new relationship needs existing columns in two different tables. At most one relationship joins two tables, and relationships form no cycle. A relationship whose table or column is removed stays saved, so undo restores a working model.
  - Rebase reports a conflict for two concurrent relationship changes, and for a pending relationship whose table a concurrent edit changes or removes.
  - `RowBridgeMetadataDelta.metadata` has the new value `"relationship"`.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo show what they changed. The changed cells flash for a moment, and the spreadsheet shell's status bar names the step and its cells, such as "Undo: Paste in B2:D9" or "Redo: Insert Rows", until the selection changes. Steps are named as in Excel's undo list: Typing, Paste, Clear, Auto Fill, Replace, Sort, Format Cells, Insert Rows and so on. Excel changes the cells silently, so a change spread over many cells, or one out of view, was hard to check. The new `history-step` grid event, `{ direction, step, range }`, reports each step for a status bar of your own.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A typed value that a data validation rule rejects now shows Excel's error alert instead of disappearing without a word. A Stop alert offers Retry and Cancel, a Warning alert Yes, No and Cancel, and an Information alert OK and Cancel, as in Excel. Retry and No return to the entry with its text selected; Yes and OK keep the value; Cancel drops it. The alert shows the rule's title and message, or Excel's default text. A formula is checked by its result. A rule whose alert is off (`policy: "allow"`) stores the value without a word.
  
  `DataValidationRule` gains Excel's Error Alert and Input Message fields: `errorStyle` (`"stop"`, `"warning"` or `"information"`), `errorTitle`, `showInputMessage`, `inputTitle` and `inputMessage`. `helpText` is the error message. The input message shows beside a selected cell of the rule, as in Excel, and screen readers hear it as the cell's description.
  
  XLSX import and export keep every one of these fields. Before, a file's input message and error message were reduced to one text, and titles and the Information style were lost.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A selected cell with a list validation rule shows a dropdown arrow just right of it, as in Excel; clicking the arrow opens the list, and clicking it again closes it. Alt+Down still opens the list.
  
  Typing in a list cell opens the list with the typed text in a box over the cell, and the list keeps only the items that contain the text, ignoring case, as Excel's AutoComplete for dropdown lists does. Typing while the list is open filters it the same way. Down and Up highlight an item; Enter or Tab stores the highlighted item, or else the item the text names, or else the text as typed, which the rule then checks. A formula typed with `=` still starts in the cell editor.
  
  F2 and a double-click on a list cell now edit its text, as in Excel, instead of opening the list.

- [#498](https://github.com/chh-ay/sheetwrite/pull/498) [`0069438`](https://github.com/chh-ay/sheetwrite/commit/006943813203de185a6167146506d4647e581557) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart over a worksheet pivot (`ChartDefinition.pivot`) plots the pivot's leaf items, as an Excel PivotChart does. Before, it showed only on dashboards. The categories are the leaf row items, with the outer items joined into each label (`East / Retail`), and each value field, for each column item, is one series. Subtotals and grand totals are never points, in compact and tabular layout. The chart follows the pivot's fields, filters and source edits, `pivotValues` picks the values it plots, and it keeps no values of its own.
  
  - The full engine computes a copy of the pivot for its charts, without totals and without cells: core anchors the copy right of the last column, and a pivot anchored right of the last column of its sheet places no output.
  - The code that reads charts over pivots loads with the first such chart. A change event names the charts when it has loaded; that event has no `epoch`.
  - With the active cell in a worksheet pivot, Insert › Charts › PivotChart adds a chart over that pivot to the right of its output.
  - XLSX export writes the chart with the values it plots, and import reads it back as a chart over the pivot.

- [#462](https://github.com/chh-ay/sheetwrite/pull/462) [`50eb898`](https://github.com/chh-ay/sheetwrite/commit/50eb89857ce7791003eb8a7e200682396ce7fd83) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks keep the saved values of linked workbooks, and XLSX files keep their external links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). A snapshot holds them in `workbook.externalLinks`: for each linked workbook, its file name (`book`), its location (`target`) and the saved cells of its sheets (`ExternalLink`, `ExternalLinkSheet`, `ExternalLinkCell`, `ExternalLinkValue`). The store gives them to the engine before formulas load, so `[Budget.xlsx]Annual!C10` shows the saved value in both engines. `validateWorkbookSnapshot` checks the shape of the links only (unique book names, targets, named sheets with cell arrays). The store checks each saved cell when it loads the snapshot, and an invalid cell fails the load with `invalid-snapshot`.
  
  XLSX import reads Excel's external link parts. Formulas that read a link, such as `'[1]Annual Plan'!C10` in the file, stay live as `'[Budget 2024.xlsx]Annual Plan'!C10`; before, they were kept as text. XLSX export writes the `[n]` form back. An unchanged link part is written byte for byte, a changed link is written from its saved values, and a workbook that a formula names without a link gets a link with no values. Formulas that name a defined name of another workbook, and DDE and OLE links, are still kept as text or dropped with a warning, as before.

### Patch Changes

- [#920](https://github.com/chh-ay/sheetwrite/pull/920) [`2578c37`](https://github.com/chh-ay/sheetwrite/commit/2578c373114eaa9e73096f24b02015fd46a7fb02) Thanks [@chh-ay](https://github.com/chh-ay)! - A click on + in the sheet tabs gives the new sheet the keys, as a click on a tab does, so typing goes into its A1, as in Excel. Before, the focus went to the tab that last had it, often another sheet's, and Enter then opened that sheet. From the keyboard, + leaves the focus on the new sheet's tab.

- [#732](https://github.com/chh-ay/sheetwrite/pull/732) [`24483e6`](https://github.com/chh-ay/sheetwrite/commit/24483e652db755884adff40f14614d3264d9eeea) Thanks [@chh-ay](https://github.com/chh-ay)! - Alt+Down on a cell with a list validation rule opens its list, as in Excel and as on a combobox. Before, only Enter, F2 and a double-click opened it. On other cells Alt+Down still moves down one row.

- [#907](https://github.com/chh-ay/sheetwrite/pull/907) [`53785b0`](https://github.com/chh-ay/sheetwrite/commit/53785b0c4272d8954aea09470302d9aeba2537e9) Thanks [@chh-ay](https://github.com/chh-ay)! - On a sheet without notes or validation rules, scrolling and the arrow keys no longer build a screen-reader description for each visible cell.

- [#709](https://github.com/chh-ay/sheetwrite/pull/709) [`72dd2d1`](https://github.com/chh-ay/sheetwrite/commit/72dd2d1f7f01b825775fdf7b818d32641b4e025a) Thanks [@chh-ay](https://github.com/chh-ay)! - Automatic text on an explicit cell or header fill contrasts with that fill: dark on light fills and light on dark fills, in light and dark themes. Before, it always took the theme's foreground, so a light fill in a dark theme showed near-white text.

- [#902](https://github.com/chh-ay/sheetwrite/pull/902) [`38708e5`](https://github.com/chh-ay/sheetwrite/commit/38708e5b0603ebb12d9dab6d5e278e5e4e442878) Thanks [@chh-ay](https://github.com/chh-ay)! - AutoComplete reads the column's entries at the first typed character of an edit. Pasting into the cell editor or deleting text before typing lists no entries and reads nothing, so committing such an edit in a long column stays as fast as any other.

- [#874](https://github.com/chh-ay/sheetwrite/pull/874) [`71a0210`](https://github.com/chh-ay/sheetwrite/commit/71a0210adfec94be382bd9a7ade622b0221e78af) Thanks [@chh-ay](https://github.com/chh-ay)! - The fill handle continues Excel's other built-in series. Quarters wrap after 4 (`Qtr3` fills `Qtr4`, `Qtr1`, `Qtr2`; also `Q3`, `Quarter 3` and `3rd Qtr`). Text that starts with an ordinal counts up (`1st Period` fills `2nd Period`, `3rd Period`). One time steps by an hour, and dates on the same day of the month (or each on the last day of its month) step by months, as `Jan-99, Apr-99` fills `Jul-99, Oct-99`. In a mixed source, each text with a number counts up once per repeat (`text1, textA` fills `text2, textA, text3`).

- [#846](https://github.com/chh-ay/sheetwrite/pull/846) [`86c368b`](https://github.com/chh-ay/sheetwrite/commit/86c368be8bea1e3ba9624a1f28b12db849dd9bd9) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter search has Excel's "Add current selection to filter". Under "(Select All Search Results)", the check box makes OK add the ticked search results to the values the column's filter keeps already, so a filter can be built from several searches. Each new search ticks all of its results, as in Excel.

- [#962](https://github.com/chh-ay/sheetwrite/pull/962) [`9c2cfab`](https://github.com/chh-ay/sheetwrite/commit/9c2cfab1f8f848b311a8faea9ddd5e252c47d626) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter list of a column that is mostly dates groups only the numbers that show as dates by year, month and day; other numbers list as they show (`15%`, `$4.50`, `7`), as in Excel. Before, they showed under the years 1899 and 1900. After **Show them** in a cut notice, the grid keeps the keyboard, so Ctrl+Z undoes it.

- [#855](https://github.com/chh-ay/sheetwrite/pull/855) [`1f2e4ea`](https://github.com/chh-ay/sheetwrite/commit/1f2e4ea0c17f03a9cc9840990590c97c98b2813e) Thanks [@chh-ay](https://github.com/chh-ay)! - After an AutoFilter filters, the spreadsheet shell's status bar says how many rows it keeps, "12 of 48 records found", as Excel's does, until the next edit. While a filter is on, the row numbers of the filtered list are blue (the theme's `selectionBorder`), as in Excel.

- [#694](https://github.com/chh-ay/sheetwrite/pull/694) [`8402ac6`](https://github.com/chh-ay/sheetwrite/commit/8402ac60786091b9ae230a84d7d62f8fa1fc9a68) Thanks [@chh-ay](https://github.com/chh-ay)! - Writing a block with many text cells packs the text for the engine with one UTF-8 encode per 65,536 strings instead of one per cell, which shortens large pastes, imports and received restores of text.

- [#1173](https://github.com/chh-ay/sheetwrite/pull/1173) [`6d5ecdd`](https://github.com/chh-ay/sheetwrite/commit/6d5ecdd23fc1b75a723573c63d30d1c4c7e7b43d) Thanks [@chh-ay](https://github.com/chh-ay)! - Importing an XLSX workbook is about 9% faster: checking the imported snapshot reads each cell's fields directly.

- [#1174](https://github.com/chh-ay/sheetwrite/pull/1174) [`0e1308c`](https://github.com/chh-ay/sheetwrite/commit/0e1308c16dfeca8a24c73bf49ce101bdf3dcfb9f) Thanks [@chh-ay](https://github.com/chh-ay)! - Importing an XLSX workbook is faster: measuring the imported snapshot no longer keeps a set of the objects above each value.

- [#795](https://github.com/chh-ay/sheetwrite/pull/795) [`650c52b`](https://github.com/chh-ay/sheetwrite/commit/650c52b566377885f836d809ce12705ee0910dea) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing a text entry completes it from the column, as Excel's AutoComplete does. When exactly one distinct text entry in the filled cells directly above and below (up to the first empty cell, and at most 100,000 rows each way) begins with the typed text, ignoring letter case, the editor shows the rest of it selected. Enter or Tab stores the entry in its own letter case; Backspace or Delete removes the added text. Formulas, numbers, dates and logical values are never completed, and IME composition completes only once it ends. The engine reads the column's distinct values once per edit, on the first typed key, and the code loads with the first edit. `config: { autoComplete: false }` turns it off, as Excel's "Enable AutoComplete for cell values" does.

- [#639](https://github.com/chh-ay/sheetwrite/pull/639) [`70865bb`](https://github.com/chh-ay/sheetwrite/commit/70865bb498b9533c68ae8bec2f4fe090ee648ac7) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart tracking no longer refreshes every formula-backed chart after unrelated value edits. While a chart tracker is attached, both engines report bounded rectangles of recomputed formulas and changed spill and pivot cells, and core names only charts whose sources intersect them. Overflow and custom stores keep the conservative refresh.

- [#629](https://github.com/chh-ay/sheetwrite/pull/629) [`fbe3a80`](https://github.com/chh-ay/sheetwrite/commit/fbe3a80f511e792cc2d829a8eb776f5da5a7f479) Thanks [@chh-ay](https://github.com/chh-ay)! - Resolving a chart and tracking which charts a commit changes cost less. `resolveChartView` looks sheets up in the store's sheet index instead of building a map of every sheet for each chart, and `ChartView.chart` is now the store's own definition instead of a deep copy, typed with the new `ReadonlyChartDefinition` (read-only all the way down), so TypeScript rejects a write into it. Development builds (`NODE_ENV=development`) freeze it, so a write from JavaScript throws. To edit a chart, copy the definition (for example with `structuredClone`) and commit it with `setChart`. Code that passed `view.chart` where a mutable `ChartDefinition` is expected needs that copy. The change tracker marks each chart once per commit in one array instead of building per-sheet sets.

- [#1072](https://github.com/chh-ay/sheetwrite/pull/1072) [`9ac0a25`](https://github.com/chh-ay/sheetwrite/commit/9ac0a25d35799c30e1fee68c8af645c4285c58a8) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart whose series share one category range reads it once per redraw instead of once per series.

- [#733](https://github.com/chh-ay/sheetwrite/pull/733) [`8114bf1`](https://github.com/chh-ay/sheetwrite/commit/8114bf167400fdc01e586d99cbccb13e5becdd6b) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts and PivotCharts over the cells take their background, text, line and font from the grid's theme, so a `theme` option or `setTheme` reaches them as it does the cells. Before, they kept the stylesheet's colours, such as the dark theme's `#0b0b0c`, on a grid of any other background.

- [#1178](https://github.com/chh-ay/sheetwrite/pull/1178) [`904dfbf`](https://github.com/chh-ay/sheetwrite/commit/904dfbfd8bc79b78e620893e8cee898f4221d6d2) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading columnar data with many numbers is faster: a `Float64Array` column is copied in one call, and a number cell skips the text parsing. Loading the data bench's 100,000 rows takes about 14% less time.

- [#1046](https://github.com/chh-ay/sheetwrite/pull/1046) [`9d2602e`](https://github.com/chh-ay/sheetwrite/commit/9d2602e9fc2b05a5ae2bc3c0af24eed8a955c188) Thanks [@chh-ay](https://github.com/chh-ay)! - The context menu closes when the user scrolls: a mouse wheel, a touch drag, Page Up or Page Down. It stays open through the page's own scrolls. Before, it closed on any scroll. On a slow machine, a right-click on a grid that had just taken the focus could open the menu and close it at once, because the focus's scroll into view arrived after the menu opened.

- [#293](https://github.com/chh-ay/sheetwrite/pull/293) [`2db15ef`](https://github.com/chh-ay/sheetwrite/commit/2db15efe6fa4d9d2948528d504281af9d72d16cd) Thanks [@chh-ay](https://github.com/chh-ay)! - Fix more bugs from the 0.6.0 audit:
  
  - Pasting `-5` or `+1` from HTML (Excel, Google Sheets) into a number column stores a number. Only text that would become a formula gets a leading quote.
  - A row or column delete shrinks a conditional-format formula range whose edge was deleted (`=SUM(A1:B4)` becomes `=SUM(A1:B2)`). Only a range with no rows or columns left becomes `#REF!`.
  - The formula bar keeps a pasted or dropped draft when the grid refreshes.
  - Formula reference highlights skip text in quotes and references to other sheets.
  - A cell edit no longer closes an open sheet tab menu in the spreadsheet shell.
  - Auto-fit row height from the menu fits the selected row under a sort or filter.
  - Search over a custom store reports data rows when the store offers `getDataWindow`.
  - A failed PivotTable placement shows its error in the form instead of an unhandled rejection.
  - A toolbar or ribbon that cannot load tells the user why in the grid's alert. The load error still reaches the host.
  - A row bridge clear lists only the cells that changed, so clearing whole columns no longer creates one object per empty cell.
  - Disposing a store ends an engine memory release that was waiting for its page loads.

- [#1334](https://github.com/chh-ay/sheetwrite/pull/1334) [`9920a33`](https://github.com/chh-ay/sheetwrite/commit/9920a33beb435d806a13eb6d6bfbdee3aca83667) Thanks [@chh-ay](https://github.com/chh-ay)! - A store whose snapshot fails late in loading, in its pivots or its columnar data, now frees its engine memory before it throws, as earlier failures already did. When a document is replaced, or a collaborator's change leaves the active sheet hidden, the grid now shows the nearest visible sheet next to it, as it does when a grid opens on a hidden sheet, instead of the first visible sheet.

- [#283](https://github.com/chh-ay/sheetwrite/pull/283) [`c267c94`](https://github.com/chh-ay/sheetwrite/commit/c267c94ebc4f2c6d4f83e361b28d44fee5956f53) Thanks [@chh-ay](https://github.com/chh-ay)! - Fix several bugs that changed user data:
  
  - Fill, copy and row or column edits keep function names such as `LOG10` and `BIN2DEC`. A reference that moves outside the sheet, before column A or row 1 or past column XFD or row 1048576, becomes `#REF!` instead of stopping at the edge. A range with such a corner becomes one `#REF!`.
  - Pasting `-5` or `+1` as plain text from another app into a number column stores a number. Only text that would become a formula gets a leading quote.
  - Case-insensitive replace keeps non-ASCII text intact when lower case changes the text length (for example `İ`).
  - Replace all skips reference cells, so the reference stays linked.
  - `loadPage` keeps empty cells, booleans and dates, the same as `loadColumnar`.
  - Editing a boolean cell shows `TRUE` or `FALSE`, and the editor reads formulas from any store.
  - Delete on a focused sheet tab does not remove the last visible sheet, and Backspace no longer removes a sheet.
  - Snapshots reject a row height of 0, the same as sheet operations, and canonical order no longer depends on the runtime locale.

- [#283](https://github.com/chh-ay/sheetwrite/pull/283) [`c267c94`](https://github.com/chh-ay/sheetwrite/commit/c267c94ebc4f2c6d4f83e361b28d44fee5956f53) Thanks [@chh-ay](https://github.com/chh-ay)! - Fix bugs that hid failures or let a peer mislead the page:
  
  - Presence publishing reports an active-sheet failure as an `error` event instead of an unhandled rejection.
  - Revision restore rejects a non-integer version from the adapter instead of storing `NaN`.
  - Copied HTML writes only safe colors, and underline with strikethrough gives one `text-decoration` value.
  - `Grid.destroy()` removes the DOM and listeners even when an earlier teardown step throws.
  - `aria-rowcount` follows inserted, deleted and filtered rows.
  - Default sync mutation IDs are random, so two clients that edit in the same millisecond do not collide.
  - Conflict recovery saves the rebased queue only after every missed version applies.
  - `SyncCoordinator.subscribe()` keeps the host's offline state.
  - A table with too many columns reports a table-column limit.

- [#327](https://github.com/chh-ay/sheetwrite/pull/327) [`9fcc918`](https://github.com/chh-ay/sheetwrite/commit/9fcc918cbf03bbf1f66767afb2b4753605fb9b54) Thanks [@chh-ay](https://github.com/chh-ay)! - Replace non-null assertions and casts in core with checks that narrow the type, and separate the steps of long core functions with blank lines. Public behavior does not change.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - The `SavedQuery.name` docs say names are unique when letter case is ignored in every alphabet, as the check compares them, not only ASCII letter case.

- [#413](https://github.com/chh-ay/sheetwrite/pull/413) [`dc9a6d5`](https://github.com/chh-ay/sheetwrite/commit/dc9a6d5fa145f5044503254b6b54e3c52ebcf866) Thanks [@chh-ay](https://github.com/chh-ay)! - Core data paths use one copy of each shared rule:
  
  - Operation, snapshot and history size checks count JSON bytes with one walker. A `toJSON` field that is not a function is ordinary data, as it is for `JSON.stringify`; symbol-keyed fields, which JSON drops, are rejected.
  - The IndexedDB pending queue rejects a batch of more than 16 versions, and a durable queue record whose version counts have holes is rejected, like every other invalid batch.
  - `grid.hideRows` and `grid.showRows` skip rows that are not whole numbers, as the store's methods do, and `grid.clearView()` or removing a filter that is not set commits nothing.

- [#1226](https://github.com/chh-ay/sheetwrite/pull/1226) [`179481e`](https://github.com/chh-ay/sheetwrite/commit/179481e4cea9487862579aa8b3f4466a6847ecbf) Thanks [@chh-ay](https://github.com/chh-ay)! - Reading CSV and pasted text is faster. The parser that `fromCsv`, `parseCsv` and paste share cleared its list of quoted-field pieces after every field, which costs time even when the list is already empty; it now clears the list only when a quoted field used it. `fromCsv` of 200,000 rows by 10 columns takes about a fifth less time, and parsing a pasted block of 1,000 rows by 10 columns about a third less.

- [#671](https://github.com/chh-ay/sheetwrite/pull/671) [`6b28827`](https://github.com/chh-ay/sheetwrite/commit/6b288270bf5a4340c1bf7d4ad7bc686ec925d9ca) Thanks [@chh-ay](https://github.com/chh-ay)! - `fromCsv` reads a plain number in a number, currency or date column straight from the input text, without building a string for it first. Imported values, quoting, `=` handling and resource errors are unchanged.

- [#1075](https://github.com/chh-ay/sheetwrite/pull/1075) [`fcc8cd7`](https://github.com/chh-ay/sheetwrite/commit/fcc8cd7ce5edde5924e51cb17cf32a0b24384404) Thanks [@chh-ay](https://github.com/chh-ay)! - A cut that waits for a paste ends when a peer sorts, edits, clears or formats its cells, or adds a note, link or merge there, as it ends after a local edit. Before, only a peer's insert, delete or move of rows or columns ended it, so a later paste could move the cells a peer's sort had put there. As in Excel, a change to the cut cells ends the cut, and Paste then does nothing.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A cut that covers rows a filter or the user hides says so: "This cut includes 12 hidden rows", and its paste "This paste moved 12 hidden rows", with a "Show them" button that clears the filters. Excel moves such rows silently; the cut and paste results are unchanged.

- [#931](https://github.com/chh-ay/sheetwrite/pull/931) [`563cd89`](https://github.com/chh-ay/sheetwrite/commit/563cd89d3cf4d830cdf6f5f474324b70614d11fb) Thanks [@chh-ay](https://github.com/chh-ay)! - Cut and paste moves the cells in Firefox and Safari as it does in Chromium, and a copy inside the grid keeps its formulas and styles there. A grid finds its own copy or cut by a token on the table of the HTML it writes, since those browsers keep no custom clipboard formats; before, the paste fell back to the copied text.

- [#834](https://github.com/chh-ay/sheetwrite/pull/834) [`5567f11`](https://github.com/chh-ay/sheetwrite/commit/5567f11476424676b6a48698fadb464667f40194) Thanks [@chh-ay](https://github.com/chh-ay)! - Cut and paste moves validation and conditional-format rules whose range lies inside the cut cells, as Excel does, and undo puts them back. A conditional-format formula follows the moved cells as a moved formula does, and a rule whose whole range the paste lands on goes. A range down to a sheet's last row or column no longer counts as a whole row or column when a cut moves its edge; only one that reaches Excel's sheet edge does.
  
  The engines add `moveFormulaCells`.

- [#1067](https://github.com/chh-ay/sheetwrite/pull/1067) [`0db57f9`](https://github.com/chh-ay/sheetwrite/commit/0db57f9c6e639c51da5709ee5b642cf099e4720d) Thanks [@chh-ay](https://github.com/chh-ay)! - A dashboard reads each item from the engine once per update, and a slicer click builds the dashboard once. KPI cards and measure pivots compute their measures on every read, so an edit under a dashboard over 100,000 rows takes less than half the time, and a slicer click about 40% less.

- [#502](https://github.com/chh-ay/sheetwrite/pull/502) [`968df36`](https://github.com/chh-ay/sheetwrite/commit/968df36c94d94a615b8b3ef03da24a6a1a0b5be1) Thanks [@chh-ay](https://github.com/chh-ay)! - The dashboard background, secondary widget text and error colors follow the theme. When `--sheetwrite-widget-muted-bg`, `--sheetwrite-widget-muted` or `--sheetwrite-widget-error` is unset, the stylesheet derives it from the widget background and text colors the grid sets, so a dark theme no longer shows a light dashboard background or light-theme greys and reds.

- [#529](https://github.com/chh-ay/sheetwrite/pull/529) [`3c9dac3`](https://github.com/chh-ay/sheetwrite/commit/3c9dac3ffd83f1427a688cde26dc65eeade1f78d) Thanks [@chh-ay](https://github.com/chh-ay)! - Editing a cell in a `date` column keeps it a date. The editor opens on the date text (`2024-02-29`, or `2024-03-01 12:00` when the serial has a time) rather than the raw serial, so committing it unchanged keeps the serial. A number typed into a date column is stored as that serial instead of as text. Custom editors receive the same date text in `CellEditorContext.text`.

- [#523](https://github.com/chh-ay/sheetwrite/pull/523) [`8a543f7`](https://github.com/chh-ay/sheetwrite/commit/8a543f7a11f9d9a9b8df6039c66e99a7c0e9bd5c) Thanks [@chh-ay](https://github.com/chh-ay)! - A date-formatted cell holding serial 60 shows 29 February 1900, as Excel does and as `DAY`, `MONTH` and `TEXT` already did. Every date code agrees: `yyyy-mm-dd` gives `1900-02-29`, `d mmm yyyy` gives `29 Feb 1900`, and `dddd` gives `Wednesday`. Typing `1900-02-29` into a date column stores serial 60. Other serials, including dates from 1904 date system workbooks, display as before.

- [#528](https://github.com/chh-ay/sheetwrite/pull/528) [`3a7e6be`](https://github.com/chh-ay/sheetwrite/commit/3a7e6befde186f767c645c2d3357b05b27aa2039) Thanks [@chh-ay](https://github.com/chh-ay)! - Weekday names (`ddd`, `dddd`) for serials 1–59 (1 January to 28 February 1900) now match Excel and `WEEKDAY`: serial 1 shows Sunday and serial 59 shows Tuesday. These names used to be a day later. Excel counts its fictional 29 February 1900 when it counts weekdays. Weekday names for serial 60 onward are unchanged.

- [#963](https://github.com/chh-ay/sheetwrite/pull/963) [`3a781b5`](https://github.com/chh-ay/sheetwrite/commit/3a781b5db5c6ac049efb0b80378b14614059c544) Thanks [@chh-ay](https://github.com/chh-ay)! - Delete and `grid.actions.clearContents()` clear the cells' values and keep their formats, as Excel's Delete does and as the API docs say. Before, they also removed the number format, bold and the other styles.

- [#720](https://github.com/chh-ay/sheetwrite/pull/720) [`41be35e`](https://github.com/chh-ay/sheetwrite/commit/41be35ed082a72cdc11f48e701aeb1c1a9e6b86a) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes more of `@sheetwrite/core`: the row bridge, number formatting, host functions and formula help, the spreadsheet shell and its pieces, tables, A1 helpers, the store, version history, rebase, pivots, framework adapter helpers, dashboards, external links, offline storage, snapshot validation, presence and comments, resource accounting, cell input and date helpers.

- [#729](https://github.com/chh-ay/sheetwrite/pull/729) [`6872937`](https://github.com/chh-ay/sheetwrite/commit/6872937a8192e800f13b5beff6fdfc0849ffa36b) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes the last undescribed `@sheetwrite/core` chart types, `showRows`, and a few parameters and return values, and several earlier descriptions now read as plain sentences.

- [#718](https://github.com/chh-ay/sheetwrite/pull/718) [`9d82d4f`](https://github.com/chh-ay/sheetwrite/commit/9d82d4ff862ee56c6cc6fe263585a536c6d41e3f) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes the most-used types, fields and functions of `@sheetwrite/core`: cell addresses and ranges, data sources, snapshots, errors, CSV and XLSX helpers, transactions, persistence, sync, and the grid's actions and events.

- [#895](https://github.com/chh-ay/sheetwrite/pull/895) [`e713730`](https://github.com/chh-ay/sheetwrite/commit/e713730a5b054cea23e3e89a673cceec37fbec97) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid's dialogs (Paste Special, Data Validation, Format Cells, Insert, Delete, the merge warning and the keyboard shortcuts) open centred in the window on a page whose CSS reset sets `* { margin: 0 }`. Before, such a reset removed the browser's `margin: auto`, and the dialogs opened at the window's top-left corner.

- [#869](https://github.com/chh-ay/sheetwrite/pull/869) [`584e85a`](https://github.com/chh-ay/sheetwrite/commit/584e85af2ee050b3663bb51a5cb6f6c57b686acb) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid's dialogs (Format Cells, Insert, Delete and the merge warning) open centred in the browser window, as Excel's do, instead of inside the grid's area. They fit any window down to 390 px wide: a short window scrolls the dialog's body, and the title, OK and Cancel stay in view. Before, Format Cells was cut to the grid's height, so at 1280 × 720 OK was below the visible part of the dialog. Each dialog is a modal `<dialog>` element in the browser's top layer, so a host's overflow, transform or stacking cannot cut it, and the rest of the page is inert while it is open.

- [#906](https://github.com/chh-ay/sheetwrite/pull/906) [`447e6b8`](https://github.com/chh-ay/sheetwrite/commit/447e6b821d539e6892fb8b8401d3fd02224b6d51) Thanks [@chh-ay](https://github.com/chh-ay)! - Distinct-value reads hand their texts to JavaScript as one string with each text's length, instead of one string per value, so JavaScript decodes them in one call. AutoComplete's first typed key, the AutoFilter dropdown of a text column and `grid.distinctValues` read many distinct texts faster. `DistinctColumn` gains `takeTextJoined()` and `takeTextLengths()`; `takeTexts()` is unchanged.

- [#1345](https://github.com/chh-ay/sheetwrite/pull/1345) [`be65ef9`](https://github.com/chh-ay/sheetwrite/commit/be65ef91bc833144eea93c6fd3fdfb2819b93af6) Thanks [@chh-ay](https://github.com/chh-ay)! - Committing a cell edit and opening the cell editor read less of the page's layout. Whether a change shows in the painted cells, and whether a move after Enter or Tab needs a scroll, now come from the grid's last frame while nothing has scrolled or resized since, instead of reading the scroller. The editor hands the focus back to the grid before it leaves the page, and the grid takes the focus without a scroll into view. Pressing a key reads the page height only for Page Up and Page Down.

- [#1341](https://github.com/chh-ay/sheetwrite/pull/1341) [`5864745`](https://github.com/chh-ay/sheetwrite/commit/5864745ab9c7dd8fd8b112141e5700f4d1ad2d39) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening and committing the cell editor do less work. The edited cell is read once instead of up to three times. F2 on a one-line cell finds the caret from the editor the browser has just laid out for focus, instead of measuring the text on a canvas. The editor is a scroll box that may show a vertical scrollbar only when its text runs past eight lines, which makes the layout of every shorter edit cheaper.

- [#1177](https://github.com/chh-ay/sheetwrite/pull/1177) [`d088d00`](https://github.com/chh-ay/sheetwrite/commit/d088d00d96be982f0de6f6e1acf55b9350607d19) Thanks [@chh-ay](https://github.com/chh-ay)! - F2 on a cell whose text is wider than the cell now opens the cell editor scrolled to the caret at the end of the text in every browser. In Firefox and Safari the caret used to start out of view until you typed.

- [#1112](https://github.com/chh-ay/sheetwrite/pull/1112) [`9cb040e`](https://github.com/chh-ay/sheetwrite/commit/9cb040e3d7f9b6849f79572594d22de2c43572e6) Thanks [@chh-ay](https://github.com/chh-ay)! - The cell editor keeps the cell's alignment and font while it edits, as Excel's in-cell editor does: right-aligned and centred text stays in place, and the cell's font family, size, bold, italic, colour, underline and strikethrough show in the editor. Under General alignment a number edits at the right, and a formula or a newly typed entry at the left.

- [#1172](https://github.com/chh-ay/sheetwrite/pull/1172) [`ba7a964`](https://github.com/chh-ay/sheetwrite/commit/ba7a96413db34d5e9a1c6ec5129abe4f730e6547) Thanks [@chh-ay](https://github.com/chh-ay)! - The cell editor writes a cell's font, colour, alignment, decoration and padding inline only when they differ from the editor's stylesheet, so opening the editor on an unformatted cell is faster. A host stylesheet that sets `.sheetwrite-editor`'s font applies again to cells without their own font, as before 0.7.0.

- [#1169](https://github.com/chh-ay/sheetwrite/pull/1169) [`2ad3db6`](https://github.com/chh-ay/sheetwrite/commit/2ad3db69ffe8303c897f080f86b9117748c3fb95) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening the cell editor no longer reads the editor's style and layout back. A one-line value takes the cell's height; only text with line breaks measures the editor, once per edit. On a 100,000-row sheet, opening the editor takes about a quarter less time and an edit commit about a seventh less. A long line now scrolls with the caret without a horizontal scrollbar, as in Excel and as before 0.7.0; on systems with classic scrollbars the editor no longer grows by a scrollbar's height.

- [#966](https://github.com/chh-ay/sheetwrite/pull/966) [`564131b`](https://github.com/chh-ay/sheetwrite/commit/564131bf69a064d72c907ad4f44b488ebc8ce64d) Thanks [@chh-ay](https://github.com/chh-ay)! - Number formats show elapsed time, as Excel does: `[h]:mm:ss` shows 1.5 days as `36:00:00`, and `[mm]` and `[ss]` count minutes and seconds. Before, `[h]` showed the hour of the day in brackets, so a typed `25:00` showed as `[1]:00:00`.

- [#922](https://github.com/chh-ay/sheetwrite/pull/922) [`ea36804`](https://github.com/chh-ay/sheetwrite/commit/ea368044005d2adc22430742e54bc3048ee10572) Thanks [@chh-ay](https://github.com/chh-ay)! - Enter after a one-click formula fix that corrects a function name ("Did you mean SUM?") stores the formula, as without a fix. Before, the fix left the caret after the corrected name, the function list opened for it, and Enter went to the list, so the editor stayed open.

- [#848](https://github.com/chh-ay/sheetwrite/pull/848) [`2c4b53c`](https://github.com/chh-ay/sheetwrite/commit/2c4b53c01a1c9b400217af60bcf88492ab8c97de) Thanks [@chh-ay](https://github.com/chh-ay)! - Enter after a run of Tab entries goes to the next row in the column where the run started, as in Excel, so a table can be typed row by row with Tab and Enter. Any other move ends the run.

- [#998](https://github.com/chh-ay/sheetwrite/pull/998) [`919881d`](https://github.com/chh-ay/sheetwrite/commit/919881d788028792d896ac13f5502204852fd7e5) Thanks [@chh-ay](https://github.com/chh-ay)! - `@sheetwrite/core` exports the types that its public methods take or return, so a host can name them: `ClipboardOutcome` (the result of `grid.actions.copy`, `cut`, `paste`, `pasteValues` and `pasteSpecial`), `PasteSpecialOptions`, `SelectionSummary` (`grid.summarizeSelection()`), `AddSheetInput`, `BorderPreset`, `CellRef`, `ClipboardWindowView`, `CompactRangeHistory`, `RangeMutationAllocationStats`, `RestoreProvenance` and `XlsxWorkbookExportContext`. `@sheetwrite/core/history` exports `AtomicHistoryStorage` and `HistoryStorageTransaction`. Before, these types appeared in signatures but could not be imported.

- [#934](https://github.com/chh-ay/sheetwrite/pull/934) [`42d356f`](https://github.com/chh-ay/sheetwrite/commit/42d356f82b79a871da19cc28d449f0b7d30ab07b) Thanks [@chh-ay](https://github.com/chh-ay)! - The fill handle, Ctrl+D and Ctrl+R copy each source cell's data validation rule to the cells they fill, in place of those cells' own rules, and land the filled values unchecked, as Excel's fill does. Fill Formatting Only copies the rules too; Fill Without Formatting keeps the filled cells' own. A copied rule's relative references now shift to where a paste or fill lands it, as Excel's do, and a rule that a paste splits keeps its formulas where its cells are.

- [#930](https://github.com/chh-ay/sheetwrite/pull/930) [`134c325`](https://github.com/chh-ay/sheetwrite/commit/134c32564620f6b06c066f765d736e7d9789cfae) Thanks [@chh-ay](https://github.com/chh-ay)! - The fill handle shows while a filter, hidden rows or a view sort is on, and a drag fills only the rows that show, as Excel's does. Before, the handle was hidden under any view.

- [#1117](https://github.com/chh-ay/sheetwrite/pull/1117) [`d0ba197`](https://github.com/chh-ay/sheetwrite/commit/d0ba197ea7fb071dccf85eaa5b5e520fef45e132) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter button sits as far from the cell's right gridline as the header text sits from its left one, centred in the row, and the header text ends the same distance before the button. A pointer opens the dropdown from an area at least 24 px wide, for touch.

- [#1099](https://github.com/chh-ay/sheetwrite/pull/1099) [`5786305`](https://github.com/chh-ay/sheetwrite/commit/57863055ec046d093637e16888f7af581c63d234) Thanks [@chh-ay](https://github.com/chh-ay)! - An AutoFilter header cell lays out its text in a box that ends before the filter button, for every alignment, as in Excel. A right-aligned header such as "Revenue" no longer runs under the button, long header text clips before it, and the cell editor ends there too.

- [#1164](https://github.com/chh-ay/sheetwrite/pull/1164) [`0af864c`](https://github.com/chh-ay/sheetwrite/commit/0af864ce11132a83f58c06e55e3bf752cbdf7ed0) Thanks [@chh-ay](https://github.com/chh-ay)! - Filtering a large sheet is faster again. Since SUBTOTAL and AGGREGATE learned to skip filtered rows, each filter change listed the rows it hides through a growing JavaScript array; it now writes them straight into one typed array. On 1,000,000 rows a contains filter takes about 38% less time, and two combined filters about 18% less.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A cut over a filtered range moves every row from the first selected row to the last, the rows the filter hides too, as Excel's cut does. Before, such a cut did nothing. Copy, delete, formatting and the fill handle still act only on the rows the filter shows.

- [#970](https://github.com/chh-ay/sheetwrite/pull/970) [`3e9a404`](https://github.com/chh-ay/sheetwrite/commit/3e9a4049bb78e5378adb66622dade74f2c1e1919) Thanks [@chh-ay](https://github.com/chh-ay)! - Find and Replace match a number in a number format by its text, as Excel does: Look in: Formulas by the formula bar's text (`1/15/2026`, `15%`), Look in: Values by the text the cell shows (`$4.50`). Before, they compared the stored number, so a date or percentage typed in a new sheet could not be found by what was typed, and `0.15` found a cell that shows `15%`. Replace rewrites that text and reads it back as typed. Sheets with no number format keep the engine's scan alone.

- [#839](https://github.com/chh-ay/sheetwrite/pull/839) [`2a786e6`](https://github.com/chh-ay/sheetwrite/commit/2a786e61ed6d37f3d84918471341c50b9e68a31c) Thanks [@chh-ay](https://github.com/chh-ay)! - Find and Replace search only the selection when more than one cell is selected, as Excel does. Before, `grid.search` and the find bar searched the whole sheet, so Replace all also changed cells outside the selection. With one cell selected, or one merged cell, they still search the whole sheet. The selection stays while you step through matches: Find Next moves the active cell inside it.

- [#782](https://github.com/chh-ay/sheetwrite/pull/782) [`445a506`](https://github.com/chh-ay/sheetwrite/commit/445a506993e22be87953b71d37783047d61c6111) Thanks [@chh-ay](https://github.com/chh-ay)! - Find selects the match it shows, as Excel's Find Next does. `search`, `findNext`, `findPrev` and `replaceCurrent` now select the active match on the active sheet and scroll to it, so typing after Find edits that cell.

- [#832](https://github.com/chh-ay/sheetwrite/pull/832) [`95c0853`](https://github.com/chh-ay/sheetwrite/commit/95c0853bead8c1d3075292a3c24eca4967d47cf6) Thanks [@chh-ay](https://github.com/chh-ay)! - New optional package `@sheetwrite/formula-assist`. `formulaAssistAddon()` predicts the rest of the formula typed in the formula bar and shows it as dimmed text after the caret. Tab takes all of it, Ctrl+→ (also ⌥→ on macOS) takes one word, and Esc hides it until the text changes. When no suggestion shows, Tab inside a call that still lacks a required argument (the argument guide shows it) writes `,` and moves to the next argument, where Excel's Tab could only refuse the formula; everywhere else Tab is Excel's. Predictions come from the workbook alone, without network or AI: a neighbouring formula that the cells above and below, or left and right, agree on, moved to the cell; and syntax (the only function or sheet the typed letters can start, closing brackets). A suggestion shows only when the benchmark measured it right at least 90% of the time and it is clearly ahead of the next one. The add-on entry only registers itself; the predictor is a separate chunk that starts loading when the grid mounts, outside the first load of the page.
  
  Core gives add-ons `formulaSuggestions(suggester)` in their grid hook, with the `FormulaSuggester`, `FormulaSuggestionSession`, `FormulaEdit` and `FormulaSheetReads` contracts, and draws the ghost text in the formula bar. The cell editor keeps Excel's AutoComplete, and without a suggester the formula bar's keys are unchanged. `openFormulaEdit`, `shownSuggestion` and `suggestionWordEnds` in `@sheetwrite/core/testing` run a suggester without a grid.

- [#1018](https://github.com/chh-ay/sheetwrite/pull/1018) [`21a2ecf`](https://github.com/chh-ay/sheetwrite/commit/21a2ecf57c54a1bca9e3ff207230de64f8d6b48d) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar's argument guide and function list take the grid's theme colours, as the cell editor's do. In a dark grid they were white, because the formula bar sits outside the grid and its help fell back to the light defaults.

- [#695](https://github.com/chh-ay/sheetwrite/pull/695) [`a2c2522`](https://github.com/chh-ay/sheetwrite/commit/a2c252203e6c1a16ea4ba004e029c62ccd517369) Thanks [@chh-ay](https://github.com/chh-ay)! - The cell editor and the shell's formula bar share one draft during an edit, as in Excel: every keystroke, paste, IME step, undo or picked reference in either shows in the other at once, Escape in either restores both, and moving focus between them keeps the edit open.

- [#307](https://github.com/chh-ay/sheetwrite/pull/307) [`5620780`](https://github.com/chh-ay/sheetwrite/commit/56207806761765cf486187dd1e72851813f75457) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste, fill and conditional-format rules now rewrite formula references with the engine's own rules (part of [#246](https://github.com/chh-ay/sheetwrite/issues/246)). `=SUM(A:A)` pasted one column right becomes `=SUM(B:B)`, and a name such as `XYZ1`, past the last column, stays a name instead of becoming `#REF!`. A row or column insert, delete or move rewrites whole columns and rows in conditional-format formulas too. Only the references that change are rewritten, so the rest of the formula keeps its spacing and case.
  
  The engines export `translateFormula`, `shiftFormulaAxis` and `moveFormulaAxis`. `shiftA1Refs` from `@sheetwrite/core` now calls the engine, so it needs `initSheetwrite()` first. `rebaseDocumentOperations` needs it too when it moves a conditional format that has a formula.

- [#847](https://github.com/chh-ay/sheetwrite/pull/847) [`89f4666`](https://github.com/chh-ay/sheetwrite/commit/89f46666470312a52aa0c54aa45dfaa7b641bcb5) Thanks [@chh-ay](https://github.com/chh-ay)! - Enter no longer stores a formula that does not parse, as in Excel. It shows "There's a problem with this formula." with the problem, then keeps the cell editor (or the formula bar) open with the problem selected. When only closing parentheses are missing at the end, Enter adds them: `=SUM(A1:A3` stores `=SUM(A1:A3)`.

- [#1014](https://github.com/chh-ay/sheetwrite/pull/1014) [`b737f5c`](https://github.com/chh-ay/sheetwrite/commit/b737f5c07cc55312b48b718349108fa11e6bbab1) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar keeps a suggestion while you type it. After `=` shows `SUM(D2:D11)`, typing `S` leaves `UM(D2:D11)`, and a character that differs takes it away. While the function list is open, a new suggestion shows when it starts with what one entry inserts, and that entry becomes the selected one; before, it showed only when it was exactly that entry's text. Tab takes the suggestion while it shows; once you move to another entry of the list, Tab takes that entry, as in Excel. `shownSuggestion` in `@sheetwrite/core/testing` takes the ghost on screen as an optional fourth argument, and the `GhostOnScreen` type describes it.

- [#915](https://github.com/chh-ay/sheetwrite/pull/915) [`7cfaa3a`](https://github.com/chh-ay/sheetwrite/commit/7cfaa3a0c371c8fbf91b83225b341981d06624b5) Thanks [@chh-ay](https://github.com/chh-ay)! - A new column type, `general`, reads what a user types as Excel's General format does: `42` is a number, `15%` is 0.15 shown as `0%`, `$4.50` is 4.5 shown as `$#,##0.00`, `1/15/2026` is a date shown as `m/d/yyyy`, `9:30 PM` is a time, and `'007` is the text `007`. New sheets, `addSheet` without `columns`, the empty columns right of a sheet's own, XLSX imports without one number format per column, and an adapter's column without `type` are `general`. Before, they were `text`, so a typed number or date in a new sheet or an opened XLSX file stayed text, and `SUM` skipped it. A column typed `text` still keeps typed text.

- [#967](https://github.com/chh-ay/sheetwrite/pull/967) [`528ee8c`](https://github.com/chh-ay/sheetwrite/commit/528ee8c8a440bd30acf63f9dca19dd9a51cc8271) Thanks [@chh-ay](https://github.com/chh-ay)! - In a `general` column, the editor opens a time on the clock of the column's `numberLocale`, as Excel's formula bar does: a typed `9:30 PM` opens as `9:30:00 PM` in `en-US` (the default), not `21:30:00`, and as `21:30:00` in `de-DE` or `en-GB`. Find with Look in: Formulas matches the same text.

- [#939](https://github.com/chh-ay/sheetwrite/pull/939) [`5124ebd`](https://github.com/chh-ay/sheetwrite/commit/5124ebd7d799c2c19048813f6b9ab695092a9496) Thanks [@chh-ay](https://github.com/chh-ay)! - Reading a long entry in a `general` column takes linear time. A pasted or stored string such as a digit, thousands of spaces and a letter made the date-and-time reading backtrack in quadratic time, which froze the grid on paste, on Enter and whenever the formula bar showed the cell. Text longer than 40 characters now skips the fraction, time and date forms, none of which is that long; it stays text, as before.

- [#958](https://github.com/chh-ay/sheetwrite/pull/958) [`03ab3d1`](https://github.com/chh-ay/sheetwrite/commit/03ab3d190f31d3c1e841ef1b616f930feedc3bf6) Thanks [@chh-ay](https://github.com/chh-ay)! - A number with no number format shows as Excel's General format shows it: no thousands separators, up to 11 characters in a cell (the minus sign not counted), and scientific notation for a number whose whole part does not fit or that is below 0.0001. So `2026` shows as `2026`, `0.0001234` as `0.0001234` and `123456789012` as `1.23457E+11`. In a narrow cell, the number takes fewer decimals or scientific notation before it shows `####`. Before, it showed `2,026`, `0` and `123,456,789,012`, and negative zero showed as `-0`.

- [#981](https://github.com/chh-ay/sheetwrite/pull/981) [`173f293`](https://github.com/chh-ay/sheetwrite/commit/173f2934f11ecf5ef149ea21f6e3721fb8e390c3) Thanks [@chh-ay](https://github.com/chh-ay)! - In a `general` column, dates follow the column's `numberLocale`, as Excel follows the region's short date. The editor opens a date as `15.01.2026` in `de-DE`, `15/01/2026` in `en-GB` and `1/15/2026` in `en-US` (the default). Typing reads a date in numbers in the same order, so typing back what the editor shows keeps the value. Before, dates always read and opened month first.

- [#965](https://github.com/chh-ay/sheetwrite/pull/965) [`6f5ab53`](https://github.com/chh-ay/sheetwrite/commit/6f5ab535096d863299ea23442f375677821aa118) Thanks [@chh-ay](https://github.com/chh-ay)! - A `general` column reads a date of two parts as Excel does: first as day and month of this year, then as month and year. `Jan-26` is 26 January of this year, `Feb-30` is February 1930, and `1/99` and `11/95` are January 1999 and November 1995. Before, `Jan-26` was January 2026 and `1/99` stayed text.

- [#415](https://github.com/chh-ay/sheetwrite/pull/415) [`d519828`](https://github.com/chh-ay/sheetwrite/commit/d519828c399b00c0f6a7646633a11853d9bf8eeb) Thanks [@chh-ay](https://github.com/chh-ay)! - The core build generates the built-in function table from the formula contract inventory instead of reading a committed copy. The published table is unchanged; the packed `@sheetwrite/core` manifest gains a `generate` script, and the `@sheetwrite/formulas` README no longer asks contributors to regenerate docs after adding a function.

- [#634](https://github.com/chh-ay/sheetwrite/pull/634) [`eabee8c`](https://github.com/chh-ay/sheetwrite/commit/eabee8c55c03c5a0f1e1f97499070126206e6946) Thanks [@chh-ay](https://github.com/chh-ay)! - Scrolling with the cell editor open and editing a cell make the browser recalculate styles and layout less often. Each paint writes the screen-reader mirror as its last step, after it has read the scroll position and placed the editor, and the cell editor reads its line height, padding and borders once when it opens instead of after every change of its size. A move that keeps the cell's size only sets the editor's position. The mirror and `aria-activedescendant` show the same rows, cells, notes and selection, in the same task as before. One order changes inside a paint: a `scroll` listener now runs before that paint updates the mirror, so it reads the mirror of the previous paint.

- [#447](https://github.com/chh-ay/sheetwrite/pull/447) [`3f5a91f`](https://github.com/chh-ay/sheetwrite/commit/3f5a91f65974b3631efd6cfd6687933effe95be5) Thanks [@chh-ay](https://github.com/chh-ay)! - Document every `Grid` member: `store`, `setActiveSheet`, `scrollToCell`, `getSelection`, `setSelection`, `defineCellRenderer`, the row and column insert and remove methods, sheet rename and move, conditional formats, hyperlinks, validation rules, protected ranges, the protection resolver, notes, `getZoom`, `on` and `refresh` now have doc comments, so editor hovers and the API reference describe them. No behaviour changes.

- [#1029](https://github.com/chh-ay/sheetwrite/pull/1029) [`41deb1b`](https://github.com/chh-ay/sheetwrite/commit/41deb1ba3892449113f9b05eebca1cc534eaaab9) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid's ARIA roles are valid: the `grid` role owns only rows and cells.
  
  - The hidden mirror `div.sheetwrite-aria` now has `role="grid"` and carries `aria-multiselectable`, `aria-rowcount`, `aria-colcount` and `aria-readonly`. It used to be a `rowgroup` inside a host with the `grid` role, and that host also held the toolbar, the sheet tabs and the panels, which a grid may not own. The host keeps its `aria-label`, so a screen reader names the grid once.
  - The host is a labelled `group` that keeps the focus and `aria-activedescendant`. Code that reads `aria-rowcount`, `aria-colcount` or `aria-readonly` from the host reads them from `host.querySelector('[role="grid"]')` instead.
  - `aria-activedescendant` names only a cell the mirror holds. While the active cell is scrolled out of the mirrored window, the host has no `aria-activedescendant`.

- [#936](https://github.com/chh-ay/sheetwrite/pull/936) [`38db3ca`](https://github.com/chh-ay/sheetwrite/commit/38db3ca59931789c768bda4a2d016568a4e7f6d9) Thanks [@chh-ay](https://github.com/chh-ay)! - Copy, the fill handle, Ctrl+D and Ctrl+R take the rows hidden with Hide Rows or a collapsed group between the selected rows, as Excel does; a series counts through them. Rows a filter hides stay out. `Store.getClipboardWindow` takes `{ dataRows: true }` to read data rows in sheet order.

- [#1184](https://github.com/chh-ay/sheetwrite/pull/1184) [`b7e20c5`](https://github.com/chh-ay/sheetwrite/commit/b7e20c551bdaa5df1aa54eb5052b7d8022240f26) Thanks [@chh-ay](https://github.com/chh-ay)! - Changing a filter on a large sheet is faster. The view now hands the engine the rows the filter keeps, which it already has, and the engine lists the rows the filter hides for SUBTOTAL and AGGREGATE itself, instead of JavaScript listing them first.

- [#1325](https://github.com/chh-ay/sheetwrite/pull/1325) [`2f458d1`](https://github.com/chh-ay/sheetwrite/commit/2f458d192c12fff75973305d89797d8a0515efbc) Thanks [@chh-ay](https://github.com/chh-ay)! - Filters are faster in workbooks without SUBTOTAL or AGGREGATE. A filter or hidden row used to send the rows it hides to the engine on every change, for formulas that skip hidden rows. The store now keeps them until a formula that may read them is entered, and sends the latest rows then. On 10,000 rows a column filter takes about 10% less time.

- [#1125](https://github.com/chh-ay/sheetwrite/pull/1125) [`f8dcdcb`](https://github.com/chh-ay/sheetwrite/commit/f8dcdcb7db1f8a1339489a4ce3775c448c12362a) Thanks [@chh-ay](https://github.com/chh-ay)! - `HistoryArchive.diffVersions` reads and rebuilds only the checkpoint pages that can differ between the two versions, so a small change of a large workbook compares in a fraction of a second instead of rebuilding both versions whole (100,000 rows × 4 columns on Linux: 10 changed cells 7.6 s → 0.33 s, 1,000 changed rows 7.9 s → 1.7 s). Pages are matched by content ID through the log's row and column alignment. The result is the same as before. Both versions are still rebuilt whole when a version's log tail holds a structural or other non-cell operation, or when more than a quarter of the pages differ.

- [#1241](https://github.com/chh-ay/sheetwrite/pull/1241) [`1b44c74`](https://github.com/chh-ay/sheetwrite/commit/1b44c7421a83fdc3be920a5071da766daf491fed) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history bounds the mutation, author and restored version IDs of a commit it records by their UTF-8 bytes, at most 256, as sync bounds mutation and author IDs. It counted UTF-16 code units, so it accepted IDs of up to 768 bytes that sync refuses. IDs already in an archive, and document IDs, keep the earlier bound of 256 UTF-16 code units, so archives written by earlier versions still open and replay.

- [#763](https://github.com/chh-ay/sheetwrite/pull/763) [`cc509fe`](https://github.com/chh-ay/sheetwrite/commit/cc509fe8d9f6fe5ec8443431b9f795ab1f300a01) Thanks [@chh-ay](https://github.com/chh-ay)! - The `DEFAULT_HISTORY_LIMITS` doc comment says what the limits are for and that a host can change them, instead of citing an issue number.

- [#793](https://github.com/chh-ay/sheetwrite/pull/793) [`908a05e`](https://github.com/chh-ay/sheetwrite/commit/908a05e9717b603c631baf0cf74fa8f2796f115e) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo, version restore and remote operations can give a sheet back the name History. Only a user's rename refuses it now: `Grid.renameSheet` (and the tab rename) reports the `reserved` issue, while `renameSheet` operations accept the name, as `addSheet` operations already did.

- [#1137](https://github.com/chh-ay/sheetwrite/pull/1137) [`9d175a5`](https://github.com/chh-ay/sheetwrite/commit/9d175a53b29c430101da6e77fd2ffd58c1e48d2f) Thanks [@chh-ay](https://github.com/chh-ay)! - `HistoryArchive.restoreVersion` with a `sync` coordinator at the archive head reads and writes only the checkpoint pages where the version and the head differ, instead of rebuilding the whole version. The restored document and its undo are the same as before.

- [#1056](https://github.com/chh-ay/sheetwrite/pull/1056) [`c5f855f`](https://github.com/chh-ay/sheetwrite/commit/c5f855feff688fdc50a6510ab348148c37245389) Thanks [@chh-ay](https://github.com/chh-ay)! - Comparing, restoring and reading a version validate the rebuilt snapshot once. The replay store takes the checkpoint that history already validated and repeats only the checks that depend on its own options (resource limits and storage), instead of walking every cell again. Results and errors do not change.

- [#1165](https://github.com/chh-ay/sheetwrite/pull/1165) [`7bd6570`](https://github.com/chh-ay/sheetwrite/commit/7bd65702c4c5bdfd724fdd8ea087cde71b8bf197) Thanks [@chh-ay](https://github.com/chh-ay)! - An imported XLSX workbook is freed as soon as the page drops it. Before, checking the imported snapshot could keep the whole workbook in memory for dozens of garbage collections: 35 MB for the XLSX benchmark corpus.

- [#294](https://github.com/chh-ay/sheetwrite/pull/294) [`f1609ee`](https://github.com/chh-ay/sheetwrite/commit/f1609ee5e6ffb6a77226780a94827e2fcc493ec5) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX and CSV failures stay small:
  
  - An XLSX error message keeps at most 8 KiB of text from the file, from the start and the end, and keeps the decoding error as its `cause`.
  - One XLSX conversion reports at most 64 warnings to `onWarning`.
  - `DelimitedTextOptionsError.context` keeps a number option value, or only `valueType` for any other value, never a copy of it.
  - A registered XLSX backend name in a failure context is cut to 256 characters.

- [#1196](https://github.com/chh-ay/sheetwrite/pull/1196) [`85823f3`](https://github.com/chh-ay/sheetwrite/commit/85823f3007b175e66c0111d1bcc98c04335598c1) Thanks [@chh-ay](https://github.com/chh-ay)! - Small transactions are faster. Before a transaction applies, Sheetwrite measures its JSON size and refuses values that JSON cannot carry. That check no longer records the path to each value and the objects above it, which only an error message needs; when it finds a problem, it checks again with them to report it. On 1,000 rows, 1,000 single-cell edits take about 15% less time and a column filter about 5% less.

- [#916](https://github.com/chh-ay/sheetwrite/pull/916) [`43e59d1`](https://github.com/chh-ay/sheetwrite/commit/43e59d1572accf43a5720c2dcc249fb12854d47b) Thanks [@chh-ay](https://github.com/chh-ay)! - The Keyboard shortcuts panel lists Paste Special (Ctrl+Alt+V, and Ctrl+Cmd+V on a Mac) under Clipboard, so a user can see and change its keys, and a conflict with it names it "Paste Special". Before, the panel left it out.

- [#791](https://github.com/chh-ay/sheetwrite/pull/791) [`c499257`](https://github.com/chh-ay/sheetwrite/commit/c4992578fe07b91b6b5e1f3070706c36758ecddb) Thanks [@chh-ay](https://github.com/chh-ay)! - Keys pressed while the find bar, a dialog, a sheet tab panel, the AutoFilter dropdown or the dashboard builder loads its code on first use now act after it opens, in order, where it left the focus. Before, typing right after Ctrl+F could edit the cell instead of filling the find field.

- [#669](https://github.com/chh-ay/sheetwrite/pull/669) [`2099b4d`](https://github.com/chh-ay/sheetwrite/commit/2099b4de3b5b9b84ce37969013ba8af545519021) Thanks [@chh-ay](https://github.com/chh-ay)! - A wrapped cell whose text has combining marks, emoji or other multi-part characters paints in time that follows the lines it shows, not the length of its text. The lines and where they break are unchanged.

- [#506](https://github.com/chh-ay/sheetwrite/pull/506) [`cd6dc20`](https://github.com/chh-ay/sheetwrite/commit/cd6dc204da50474d221f33f634b3e5d097649b51) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid destroyed while optional code loads no longer calls its freed engine. A chart over a pivot that starts loading the pivot views, an XLSX export that loads the pivot export code, Insert › New Dashboard, the panels that the ribbon, Edit Links, Queries & Connections and Version History open, and `updateExternalLinks` waiting on its resolver now check whether the grid or its store is gone when the wait ends. The export and `updateExternalLinks` then reject with an `aborted` error, `loadPanels` rejects with the grid's `AbortError`, and the others do nothing. Before, the engine could fail with "null pointer passed to rust".

- [#375](https://github.com/chh-ay/sheetwrite/pull/375) [`d078939`](https://github.com/chh-ay/sheetwrite/commit/d0789397aa1d91efdb6de0d3e3ccd1e6b03751c6) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep the store and its error helpers out of webpack's initial chunk when an app only initializes core. The lazy XLSX import and export module no longer imports the store; the grid checks that an exported sheet is complete before the lazy module runs.

- [#1108](https://github.com/chh-ay/sheetwrite/pull/1108) [`a181de6`](https://github.com/chh-ay/sheetwrite/commit/a181de67e770c1e0f293c60dd971233adf4ea0f3) Thanks [@chh-ay](https://github.com/chh-ay)! - Updating linked workbooks (Edit Links' Update All, or any `setExternalLinks` change) recalculates only the formulas that read a value that changed. A link that keeps its book, sheet names, names and sheet extents keeps its sheets in the engine, and only its changed cells are written. Before, every update removed and added every link sheet, and each of those steps relinked every formula in the workbook and recalculated every formula on the sheets that read a link. With 10 links read by 10,000 formulas, an update took 450 ms; now it takes 18 ms. A link whose sheets, names or extents change takes the old path. Values do not change.

- [#1100](https://github.com/chh-ay/sheetwrite/pull/1100) [`a130048`](https://github.com/chh-ay/sheetwrite/commit/a1300481a1303703be1234d16e0b3fe165e96068) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening a list validation rule's dropdown (Alt+Down or the cell's arrow) no longer blanks the cell: it keeps showing its value, with that value highlighted in the list, as in Excel. Typed text still replaces the value and filters the list.

- [#330](https://github.com/chh-ay/sheetwrite/pull/330) [`52daf35`](https://github.com/chh-ay/sheetwrite/commit/52daf35c41d27a52d827d87adcb005595ebe1605) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook or snapshot that loads with hidden rows, collapsed row groups, filters or sort keys now shows its saved view at once. Before, the store view (`hasView`, `viewRowCount`, `viewRowOf`) ignored them until the first row or filter change on that sheet, and `SUBTOTAL` counted the rows that a saved filter hides. A sheet added from a snapshot, for example when you undo a sheet removal, also gets its saved view.

- [#1049](https://github.com/chh-ay/sheetwrite/pull/1049) [`dcfaf3e`](https://github.com/chh-ay/sheetwrite/commit/dcfaf3ef24cf271b2d2214cea3e94318d6561d46) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste Special's default Ctrl+Cmd+V is Excel for Mac's and now applies only on macOS. On Windows and Linux the default is Ctrl+Alt+V alone, so the Keyboard shortcuts panel no longer marks a default the operating system keeps (Ctrl with the Windows or Super key) ([#1044](https://github.com/chh-ay/sheetwrite/issues/1044)).

- [#792](https://github.com/chh-ay/sheetwrite/pull/792) [`9a3f153`](https://github.com/chh-ay/sheetwrite/commit/9a3f153a1b15cad4530bb241596ac29fb40df441) Thanks [@chh-ay](https://github.com/chh-ay)! - Merging a range in which more than one cell holds a value from the toolbar, the ribbon's Merge & Center or the context menu warns first, as Excel does: "Merging cells only keeps the upper-left value and discards other values." OK merges, as one undoable step; Cancel or Escape leaves the cells as they were. From code, `grid.actions.merge()` and `mergeAndCenter()` merge before they return and keep only the upper-left value, as Excel's `Range.Merge` does in a macro with `DisplayAlerts = False`; `merge({ ask: true })` and `mergeAndCenter({ ask: true })` warn first, as the toolbar does. The warning, a modal dialog, loads the first time it opens, and keys pressed meanwhile reach it. Tab stays inside the dialog, Enter chooses OK, Escape cancels, and the grid gets its focus back when it closes. Its styles are in `styles/grid.css`, themed with the widget variables.

- [#1026](https://github.com/chh-ay/sheetwrite/pull/1026) [`7e2efac`](https://github.com/chh-ay/sheetwrite/commit/7e2efacda3cd7a2adc63f1164b166c45acdde5b8) Thanks [@chh-ay](https://github.com/chh-ay)! - A screen reader hears each cell as the grid shows it. The hidden ARIA mirror used to hold the stored value, such as `45351` or `0.125`, where the canvas shows `2024-02-29` or `12.5%`. It now takes the same text as the canvas: the cell's number format from its style or its column, General when it has none, and TRUE or FALSE for a logical. The text comes from the same formatted-text cache, so a paint does no more work.

- [#499](https://github.com/chh-ay/sheetwrite/pull/499) [`01b399c`](https://github.com/chh-ay/sheetwrite/commit/01b399ccf838032efe327e3dd63e301b7678ad11) Thanks [@chh-ay](https://github.com/chh-ay)! - Moving rows or columns (`moveRows`, `moveColumns`) moves the cells, as Excel's Cut and Insert Cut Cells does, and every reference in the workbook follows the cells it names. Before, a move ran as a delete and an insert: references to the moved cells became `#REF!`, and a moved formula read the cells that took its old place. A range loses a moved row or column at its edge and grows by a block that lands inside it, as in Excel, and undo restores the formulas that lost a row or column. A move that would split a table is refused, as in Excel.
  
  The engines add `CellStore.moveRows`, `CellStore.moveCols` and `CellStore.moveLosses`. `CellStore.moveNamedFormulaSource` is removed: the engine moves defined-name formulas itself.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The shell's name box works as Excel's does:
  
  - It takes every cell the grid shows and lets you edit. Before, it refused a cell right of the sheet's own columns, such as `H2` on a sheet with columns A to G, although the grid showed that column and accepted typing in it.
  - It shows and reads the sheet's row numbers, as the row headers do, also while a filter, hidden rows or a view sort change which rows show. Before, it showed and read positions in the view, so under a filter it showed `G3` for the cell in sheet row 6, and `G2:G49` selected 48 shown rows instead of the shown rows among sheet rows 2 to 49. A typed range now selects the rows of it that show; a cell whose row does not show is refused.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's Number Format box names the format as Excel does. After Ctrl+Shift+$, %, !, # or @, and after the Percent Style and Comma Style buttons, it shows Currency, Percentage, Number, Date or Time instead of Custom: a code that is not a preset shows the Format Cells category that makes it, and only a code no category makes shows Custom.

- [#734](https://github.com/chh-ay/sheetwrite/pull/734) [`7d12ea7`](https://github.com/chh-ay/sheetwrite/commit/7d12ea7e80c5957289590fe32b6505cb2721d956) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon's and toolbar's number-format box shows the format a cell displays: its column's `numberFormat` when no style sets one, as in Excel. Before, a cell in a percentage column showed "General". `getFocusCellStyle()` now includes that column format.

- [#979](https://github.com/chh-ay/sheetwrite/pull/979) [`cc81770`](https://github.com/chh-ay/sheetwrite/commit/cc817704349f299167024fa91702dfa9941a3431) Thanks [@chh-ay](https://github.com/chh-ay)! - A number format's color now paints the number, as in Excel: `#,##0;[Red]-#,##0` shows a negative number in red. The eight color names and `[Color1]` to `[Color56]` from Excel's default palette work, and the color takes priority over the cell's font color. The Sample in Format Cells shows the color too. A condition such as `[Red][<=100]0;[Blue][>100]0` now chooses the section. Before, the color and the condition had no effect.

- [#971](https://github.com/chh-ay/sheetwrite/pull/971) [`2ffafbc`](https://github.com/chh-ay/sheetwrite/commit/2ffafbcd4de32333297370a26fe6ae662a13dbe0) Thanks [@chh-ay](https://github.com/chh-ay)! - A commit does less work when a sync queue holds it and while the grid paints. A sync coordinator without listeners no longer copies each queued commit and its state for events nobody receives, and makes its mutation IDs from a table of hex digits. The undo history keeps a running total of its snapshot bytes instead of adding up all entries on every edit. The screen-reader mirror compares the window with what it wrote last instead of reading every attribute back from the page. Events, IDs, undo limits and the mirror's content do not change.

- [#468](https://github.com/chh-ay/sheetwrite/pull/468) [`8229709`](https://github.com/chh-ay/sheetwrite/commit/82297093792ceda7833750a2896e13fca515b216) Thanks [@chh-ay](https://github.com/chh-ay)! - The pivot field list, dashboard slicers (in the view and in XLSX export), Insert › Chart and the Sort panel's header labels read their source cells in bulk windows instead of one cell at a time. Results are unchanged.

- [#900](https://github.com/chh-ay/sheetwrite/pull/900) [`1e87f54`](https://github.com/chh-ay/sheetwrite/commit/1e87f541ef21ac9f5956a4e4a6b219a38312c66e) Thanks [@chh-ay](https://github.com/chh-ay)! - `SheetwriteError`'s doc comment now says plainly what it is, with the 8 KiB message limit as a note. `createGrid` documents its `opts` parameter, and so do the other exported functions that described only some of their parameters (`createGridFromSnapshot`, `createRibbon`, `createToolbar`, `createNameBox`, `createFormulaBar`, `createSelectionStatus`, `createSpreadsheetShell`, `parseCsv`, `fromCsv`, the XLSX import and export functions, the external link functions, `previewFormula`, `resolveChartView`, `validateWorkbookSnapshot` and `validWorkbookTable`), so editor hovers list every parameter. No behaviour changes.

- [#1228](https://github.com/chh-ay/sheetwrite/pull/1228) [`357de51`](https://github.com/chh-ay/sheetwrite/commit/357de51a2a5b18517fc1e998b4951180fb646e7e) Thanks [@chh-ay](https://github.com/chh-ay)! - Pasting a block of cells is faster. Before a paste applies, Sheetwrite measures the size of the block it builds, and it checked each of the block's values and styles as if a caller might have put a getter on it. The paste built those lists itself, so the measurement now reads them directly, as it already does for `setBlock` input. Pasting 1,000 rows by 10 columns of text takes about half the time.

- [#959](https://github.com/chh-ay/sheetwrite/pull/959) [`6969911`](https://github.com/chh-ay/sheetwrite/commit/696991182d8a891359b891614ee637f3e3c4f22b) Thanks [@chh-ay](https://github.com/chh-ay)! - A paste from Excel keeps the cells in Excel's Text format as text, as Excel does. Excel marks them in the HTML it copies (`mso-number-format:"\@"` or `x:str`); before, a new sheet or an imported column read them as typed entries, so `007` became 7 and a text `1/15/2026` became a date. Such a cell also takes the Text format `@`, except with Paste Values. Plain text from Excel still reads as typed entries, as it does in Excel.

- [#777](https://github.com/chh-ay/sheetwrite/pull/777) [`8811203`](https://github.com/chh-ay/sheetwrite/commit/88112034d5d59304949828810aa7394580a9ae33) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste lands on the top-left cell of the selection, and when the selection is a whole multiple of the copied block the block repeats to fill it, each copy with its own shifted references, as in Excel.

- [#973](https://github.com/chh-ay/sheetwrite/pull/973) [`9d8db5d`](https://github.com/chh-ay/sheetwrite/commit/9d8db5d2fd4bf7e638880707688641c5ef0c0a30) Thanks [@chh-ay](https://github.com/chh-ay)! - A paste that runs past the sheet's last row or column adds the rows and columns it needs, and a moved cut adds the rows it needs, in one undo step, as Excel's sheet holds them. Before, a paste of 2,000 rows into a new sheet of 1,000 rows kept the first 1,000 and dropped the rest without a word, and columns past the last one the grid showed were dropped too. A paste that would end past the sheet's row limit (1,000,000 rows) changes nothing, and the grid says why.

- [#909](https://github.com/chh-ay/sheetwrite/pull/909) [`d8ea533`](https://github.com/chh-ay/sheetwrite/commit/d8ea533663d71ca9892a992a300dac477f0a4a1c) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste and Paste Special apply the limits of pasted text to a table copied as HTML and to a copy from another Sheetwrite grid: 32 MiB, 1,000,000 rows, 16,384 columns and 1,000,000 cells. Before, only plain text had limits, so a web page could put a table of millions of cells on the clipboard.
  
  - The size is checked before the table is parsed, and the rows, columns and cells while it is read.
  - HTML past the limits gives way to the copied text, when the clipboard holds some. Otherwise the paste is refused with `DelimitedTextResourceError`, as too large a text is.
  - A copy from the same grid pastes whatever its size. Its cells are in memory, so only the token at the start of its payload is read.

- [#937](https://github.com/chh-ay/sheetwrite/pull/937) [`7fea1fa`](https://github.com/chh-ay/sheetwrite/commit/7fea1fa40e3e0ce98d9c2cc2180da9f2f6095748) Thanks [@chh-ay](https://github.com/chh-ay)! - A pasted block over a filtered range, or over rows hidden with Hide Rows, writes into consecutive sheet rows from its first cell, the hidden rows included, as Excel's paste does. The grid says "This paste wrote into N hidden rows" with **Show them**. Before, a filter made the block go only into the shown rows, so the same paste changed different cells than in Excel. One copied value pasted over a filtered selection still fills only the shown cells, and under a view sort a block still takes the shown rows.
  
  After such a paste, the context menu's Paste Options row offers **Paste into visible rows only** (new context-menu action `pasteVisibleRows`, `grid.actions.pasteVisibleRows()`, and `grid.canPasteVisibleRows()`): it pastes the same cells again on the shown rows only, as one undo step.
  
  A paste over a filtered range of more than 10,000 cells now writes them all. Before, it wrote nothing and still resolved `"done"`.
  
  A paste the grid refuses (a protected range, the host's admission, or a document limit) now says "Nothing was pasted" and why, and resolves the new `ClipboardOutcome` `"rejected"` instead of `"done"`. Paste into visible rows only is offered only after a paste that applied, and it undoes only that paste.

- [#978](https://github.com/chh-ay/sheetwrite/pull/978) [`16bf225`](https://github.com/chh-ay/sheetwrite/commit/16bf225eddab9cb30e10fa52a8d8c013579759a2) Thanks [@chh-ay](https://github.com/chh-ay)! - Under a view sort, and with Paste into visible rows only, a block taller than the rows left from the selected cell down is refused with a message, instead of being cut off without a word. A refused Paste into visible rows only keeps the paste it would have replaced.

- [#565](https://github.com/chh-ay/sheetwrite/pull/565) [`6525a47`](https://github.com/chh-ay/sheetwrite/commit/6525a470ab709feaa5973916e131782e8dad9e14) Thanks [@chh-ay](https://github.com/chh-ay)! - The pivot field list reads a field's distinct values from the engine in one call over the pivot's source rows, instead of reading the source column in windows. Dashboard pivot outputs and pivot source fields hand their buffers over instead of copying them. Results are unchanged.
  
  - `CellStore.distinctValuesInRows(sheet, col, startRow, endRow, limit)` returns the distinct values of one column over a range of data rows.
  
  Removed: `PivotOutput.kinds()`, `numbers()` and `texts()`; use `takeKinds()`, `takeNumbers()` and `takeTexts()` instead.
  Removed: `PivotFields.names()` and `types()`; use `takeNames()` and `takeTypes()` instead.

- [#1244](https://github.com/chh-ay/sheetwrite/pull/1244) [`9348f26`](https://github.com/chh-ay/sheetwrite/commit/9348f26e6f7adf5fae8cbaac9a163ccdbbc29867) Thanks [@chh-ay](https://github.com/chh-ay)! - Cancel in a pivot value field's Number Format editor gives focus back to the field's menu button. Focus was lost.

- [#670](https://github.com/chh-ay/sheetwrite/pull/670) [`b7d6a66`](https://github.com/chh-ay/sheetwrite/commit/b7d6a66397d7334623c5cd7479a58f53ab0de05b) Thanks [@chh-ay](https://github.com/chh-ay)! - An open PivotTable Fields panel no longer reads the pivot's whole source after every edit. A commit that changes only cells re-reads the source fields only when it writes to a sheet the pivot reads, or when those sheets hold formulas or another pivot's output. Other commits compare the definition and data model as before.

- [#860](https://github.com/chh-ay/sheetwrite/pull/860) [`580ec80`](https://github.com/chh-ay/sheetwrite/commit/580ec80a269124b4cc15b73ee54e6445c7b8a43a) Thanks [@chh-ay](https://github.com/chh-ay)! - Under a filter or sort view, pointing at cells while typing a formula writes sheet references, as Excel does: the cell shown as row 7 is `C7`, not its position in the view. The cell editor's accessible name gives the row number the row header shows.

- [#1032](https://github.com/chh-ay/sheetwrite/pull/1032) [`25f919f`](https://github.com/chh-ay/sheetwrite/commit/25f919f74ce47916dfa2d68f21310e2311595c62) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula preview shows nothing while the formula ends in a name you are still typing, such as `=AVER` while the list offers AVERAGE, instead of `= #NAME?`, as Excel shows no result there.

- [#1329](https://github.com/chh-ay/sheetwrite/pull/1329) [`a06f1c9`](https://github.com/chh-ay/sheetwrite/commit/a06f1c9318a843783a9c149c49b75ca070bb8a81) Thanks [@chh-ay](https://github.com/chh-ay)! - Query column names and query names now count as the same name when they differ only in Unicode form, such as "Ä" typed as one character or as "A" with a combining diaeresis, as table names and headers already do. A query whose output columns differ only that way is refused with `duplicate-column` when it is defined, instead of failing later when a refresh writes its table. Two saved queries named that way are refused as duplicates, and the Power Query export renames the second one.

- [#1052](https://github.com/chh-ay/sheetwrite/pull/1052) [`719ad6e`](https://github.com/chh-ay/sheetwrite/commit/719ad6ea2bcafe607cbae3046ec86e7b0cf830a2) Thanks [@chh-ay](https://github.com/chh-ay)! - Refreshing a saved query writes its table faster. A packed block interns each entry of its style table once, on first use, instead of once per cell, and the queries package lays out the output block without an object per cell. Cells, styles and style ids do not change.

- [#320](https://github.com/chh-ay/sheetwrite/pull/320) [`5409cb5`](https://github.com/chh-ay/sheetwrite/commit/5409cb525b6a0946f890b2c4cf3b897512b3ce9f) Thanks [@chh-ay](https://github.com/chh-ay)! - Unmounting a React, Vue or Svelte grid destroys it and aborts its pending summaries, lazy chrome, clipboard work and built-in saves without an error event. Late initialization and publication failures from an unmounted or replaced grid are not reported. Shared WASM initialization continues for other mounted grids.
  
  **Upgrade checklist:** treat an `AbortError` from `grid.summarizeSelection()` after unmount as cancellation. Destroy host-created sync and collaboration coordinators yourself when the view is removed.

- [#1086](https://github.com/chh-ay/sheetwrite/pull/1086) [`f6f2ded`](https://github.com/chh-ay/sheetwrite/commit/f6f2dede3688977a9160ed5342ecb430758b2308) Thanks [@chh-ay](https://github.com/chh-ay)! - An edit finds the formulas that read a cell through a range much faster when many ranges share the cell's columns or rows, as a SUM across each row does. The engine's range index now scans the axis that ends first instead of always the columns. On a sheet with a SUM in each of 10,000 rows, one transaction of 300 one-cell edits took 406 ms in the engine before and 3.4 ms after. Results and recalculation order do not change.

- [#628](https://github.com/chh-ay/sheetwrite/pull/628) [`a07effe`](https://github.com/chh-ay/sheetwrite/commit/a07effef4613a3ea6aa7d09189eeaedbb627e320) Thanks [@chh-ay](https://github.com/chh-ay)! - `rebaseDocumentOperations` copies a local operation only when a remote row or column change rewrites it, and the copy shares the cell payloads the rewrite does not touch. Before, it deep-copied every local operation up front, which was almost all of the time it took. The result can now hold your own operation objects, so treat it as read-only. Your operations are still never modified.

- [#974](https://github.com/chh-ay/sheetwrite/pull/974) [`b0745d8`](https://github.com/chh-ay/sheetwrite/commit/b0745d8391375badf5ec0163698c7f1c5e405b0c) Thanks [@chh-ay](https://github.com/chh-ay)! - A paste larger than a paste may be is refused with a plain message that says how large it is, such as "Nothing was pasted: this paste has 16,385 columns, and a paste can have at most 16,384.", and no error reaches the page. `grid.actions.paste()`, `pasteValues()` and `pasteSpecial()` resolve `"rejected"` instead of rejecting, as their docs say.

- [#1240](https://github.com/chh-ay/sheetwrite/pull/1240) [`247cc28`](https://github.com/chh-ay/sheetwrite/commit/247cc28384b3f97f54145471bc562c2b4193e485) Thanks [@chh-ay](https://github.com/chh-ay)! - The Relationships panel checks a relationship's keys before it saves it. It saved the relationship, checked the keys, and undid the save when they did not resolve: that sent the change to collaborators for a moment, left a redo step, and the undo was not tied to the save, so it could undo a different change. A refused relationship is now never committed. The full engine adds `CellStore.relationshipKeyStatus`, which checks the keys of a relationship that is not saved.

- [#1076](https://github.com/chh-ay/sheetwrite/pull/1076) [`8b480d0`](https://github.com/chh-ay/sheetwrite/commit/8b480d03f060628222bad4f0867eae860bb5be8d) Thanks [@chh-ay](https://github.com/chh-ay)! - A remote edit recalculates only the formulas that read the cells it writes. Before, every remote cell edit that a `SyncCoordinator` applied recalculated every formula on its sheet. The engine gains `beginRemoteLoad`, which the store calls for remote operations instead of `beginPageLoad`: their writes still keep cells with an unacknowledged local edit. Snapshot and datasource page loads still recalculate the whole sheet, and so does a remote edit that writes more than about one cell per 64 formulas of its sheet, where that is cheaper. Values do not change.

- [#689](https://github.com/chh-ay/sheetwrite/pull/689) [`04fa4c1`](https://github.com/chh-ay/sheetwrite/commit/04fa4c1008c29d4a2535863f8007aa3a40c95f37) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo of a large clear builds its compressed `restoreBlock` faster: base64 uses the runtime's native `Uint8Array` encoder when it has one, history sizing no longer formats each number as text, and the store no longer re-checks the shape of a block the engine just built. Decoding a received `restoreBlock` also uses native base64 when available and still accepts only the canonical encoding. The wire format and every limit are unchanged.

- [#333](https://github.com/chh-ay/sheetwrite/pull/333) [`8c9bc55`](https://github.com/chh-ay/sheetwrite/commit/8c9bc55a0661ee138e16d7f1594c53bf626c5157) Thanks [@chh-ay](https://github.com/chh-ay)! - Roll back restored pending commits if a later stored record cannot apply. Keep each record's paged acknowledgement revision and preserve user undo history when restore fails.

- [#509](https://github.com/chh-ay/sheetwrite/pull/509) [`21f64aa`](https://github.com/chh-ay/sheetwrite/commit/21f64aa87263d59cb996b0e04da9801a7deceebf) Thanks [@chh-ay](https://github.com/chh-ay)! - A compact or automatic ribbon no longer moves the grid when it arrives. The grid and `createSpreadsheetShell` reserve the height the ribbon will take, compact or full for the host's width, instead of the full height, so on a narrow host the rows below no longer jump up 56 px after the ribbon chunk loads.

- [#1045](https://github.com/chh-ay/sheetwrite/pull/1045) [`fc548cb`](https://github.com/chh-ay/sheetwrite/commit/fc548cbfc5331138197ca7bf0eb90858b214eb87) Thanks [@chh-ay](https://github.com/chh-ay)! - In the full ribbon, a folded group's button names the group on at most two lines, with the same rule as large buttons: a one-letter word or "&" is never left at a line break on its own. At 390 px, "Get & Transform Data" used to wrap onto three lines and run into the caption under it. A folded group no longer shows the caption, as in Excel's narrow ribbon, because the button already names the group. The button's accessible name stays whole.

- [#1142](https://github.com/chh-ay/sheetwrite/pull/1142) [`5e04e20`](https://github.com/chh-ay/sheetwrite/commit/5e04e20b3f6bf60a79abe7b0038591ddfda28d29) Thanks [@chh-ay](https://github.com/chh-ay)! - A ribbon button never shrinks to an icon without its label. As the ribbon narrows, a group's large buttons become small ones with their labels beside them, and a group that still does not fit collapses into one button with the group's icon and name (such as **Show/Hide**), whose dropdown lists its commands in one column with their labels. Groups collapse in the same order as before. If the collapsed groups still do not fit, the last ones move into one **More** button at the end of the row instead of being cut off. The compact ribbon's gear now shows its name, **Shortcuts**, beside the icon. Running a command from a ribbon dropdown closes the dropdown, as in Excel; focus goes where the command leaves it, such as a panel it opens, or else to the grid.

- [#1036](https://github.com/chh-ay/sheetwrite/pull/1036) [`270c1c6`](https://github.com/chh-ay/sheetwrite/commit/270c1c6706ee5e50c7e4fc14fba2b23040df519b) Thanks [@chh-ay](https://github.com/chh-ay)! - Large ribbon buttons no longer leave one letter on a line of its own. A one-letter word is tied to the next word (or to the word before when it ends the label), so Sort A to Z and Sort Z to A break as "Sort" / "A to Z", the way Excel's two-line labels read. Accessible names and tooltips do not change.

- [#901](https://github.com/chh-ay/sheetwrite/pull/901) [`5c1da08`](https://github.com/chh-ay/sheetwrite/commit/5c1da089e5cf34069c34de4bbdde01ef51a67e9e) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon no longer cuts a tab label off when the tabs do not fit, as on a 390 px phone. The last tabs move into a **More tabs** menu instead, and picking one brings it into the row. On touch screens (`pointer: coarse`), the ribbon's minimize button, split-button arrows such as Paste options, the sheet tabs with their options and add buttons, and dashboard slicer buttons with Clear are now at least 24 by 24 px (WCAG 2.2 target size). The ribbon and sheet tab bar keep their heights, and mouse layouts keep their density.

- [#1035](https://github.com/chh-ay/sheetwrite/pull/1035) [`7979c26`](https://github.com/chh-ay/sheetwrite/commit/7979c2662d014adec99036f60571b7e39b31bcce) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon opens on the Home tab, as Excel does, also when `keyboardSettings` adds the File tab before it. File stays the first tab. It used to open on File and show only Import and Keyboard Shortcuts. When the selected tab disappears, the ribbon also goes back to Home rather than the first tab.

- [#293](https://github.com/chh-ay/sheetwrite/pull/293) [`2db15ef`](https://github.com/chh-ay/sheetwrite/commit/2db15efe6fa4d9d2948528d504281af9d72d16cd) Thanks [@chh-ay](https://github.com/chh-ay)! - In Safari (WebKit), a ribbon or toolbar menu opened from the keyboard stays open. Before, focus on the first menu item scrolled the page, and the scroll closed the menu at once. A page scroll now closes a ribbon or toolbar popup only when its button moves, so a late scroll event for an earlier scroll does not close a menu that just opened.
  
  Ribbon tab and mode changes now finish their layout before the next command can open a menu. A late toolbar size notification no longer closes an open More commands group when its width has not changed. Keyboard menus stay open until dismissed, and Escape returns focus to their button.

- [#474](https://github.com/chh-ay/sheetwrite/pull/474) [`b029afe`](https://github.com/chh-ay/sheetwrite/commit/b029afe02f2a0933a1efb451dcc8cebc4d3773c7) Thanks [@chh-ay](https://github.com/chh-ay)! - At narrow widths the ribbon fades out a tab label cut off by the tab list, so it no longer runs into the Compact button.

- [#776](https://github.com/chh-ay/sheetwrite/pull/776) [`134b277`](https://github.com/chh-ay/sheetwrite/commit/134b2772d91731c18d1d57bb3402342abebfbc09) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert row above or below, Delete row, Insert column left or right, Delete column, Hide rows, Hide columns and Auto-fit rows act on every row or column of the selection, as in Excel, instead of only the active cell's.

- [#1151](https://github.com/chh-ay/sheetwrite/pull/1151) [`aa99f9b`](https://github.com/chh-ay/sheetwrite/commit/aa99f9b3ce6ed2e37febd0391271dd4901fd267d) Thanks [@chh-ay](https://github.com/chh-ay)! - Scrolling a cell into view moves by whole columns and rows, as in Excel and Google Sheets. Arrow keys, Find, the Name Box, a selection change and `grid.scrollToCell` used to stop with the target's far edge at the edge of the view, so the first column or row on screen was cut part way, such as "ger" left of a "Manager" column. Going right or down, they now stop where the first column and row on screen start at their gridlines and the target still shows whole. This holds with frozen panes, hidden columns and rows, and zoom from 50% to 200%. A cell wider or taller than the view shows from its own left or top edge. The scroll area ends up to one column and one row past the last ones, so the last column and row can be reached this way too. Scrolling with a wheel, trackpad or scrollbar still moves by pixels. The visible area now leaves out classic scrollbars, so a target no longer ends under one.

- [#708](https://github.com/chh-ay/sheetwrite/pull/708) [`e031c88`](https://github.com/chh-ay/sheetwrite/commit/e031c884894634abb442915d574a810908e3cd08) Thanks [@chh-ay](https://github.com/chh-ay)! - Paged datasource prefetch follows scroll speed and fetch time. The grid looks ahead by the distance it scrolls during one fetch (from the measured p90 fetch time) plus one view, also sideways when it scrolls across columns, within the paged cache budget. A fling or scrollbar drag fetches around where the view will be when the fetch returns instead of the rows it passes, and cancels requests for rows already passed. The lookahead shrinks as a fling slows down.

- [#1219](https://github.com/chh-ay/sheetwrite/pull/1219) [`00996f2`](https://github.com/chh-ay/sheetwrite/commit/00996f20652e56b91b85629aa7f5b2fdfc24d1e5) Thanks [@chh-ay](https://github.com/chh-ay)! - Selecting a range is faster when a toolbar, a ribbon or an `onCommandStateChange` handler follows the command state. To tell whether Bold, the alignments, Wrap and Border are on, off or mixed, the grid read every selected cell's value and style; on a sheet without a sort, filter or hidden-row view that is not paged, it now asks the engine for the distinct styles of each selected rectangle. Selecting 64 by 64 cells with a command-state handler takes about a third of the time it did.

- [#690](https://github.com/chh-ay/sheetwrite/pull/690) [`b9b17b8`](https://github.com/chh-ay/sheetwrite/commit/b9b17b8f7703f0158be05263ad2e8a8ca2ed3e77) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.applyTransaction`, `grid.applyRemoteOperations` and `SheetwriteStore.applyTransaction` read each entry of a `setBlock` operation's `block.values` and `block.styleIds` arrays once, by index, into a private copy that validation, the store, history, sync and the `change` event all use. An accessor entry in those two arrays is now read once instead of rejected, and a getter that throws gives a `SheetwriteError` with code `invalid-argument`. Nothing else changes: every other `setBlock` field (including `range`, `formulas`, `refs` and `styleTable`), every other operation type, holes, non-finite numbers and byte limits keep today's validation, and getters there are still rejected without running. Admitting a 1,000,000-cell block no longer reads a property descriptor per cell.

- [#746](https://github.com/chh-ay/sheetwrite/pull/746) [`9e146db`](https://github.com/chh-ay/sheetwrite/commit/9e146db90cee052dabae74e33ca31f57d531cb89) Thanks [@chh-ay](https://github.com/chh-ay)! - A `setBlock` operation taken from a `change` event, an apply result, a permission callback or a sync guard and then sent again is copied again before it is measured. A getter added to an entry of its `block.values` or `block.styleIds` can no longer store a value that `maxEncodedBytes` would reject. A hole in those arrays stays a hole even when `Array.prototype` has that index, and is rejected as before.

- [#683](https://github.com/chh-ay/sheetwrite/pull/683) [`a62346d`](https://github.com/chh-ay/sheetwrite/commit/a62346dc5b6abdcc700ecdae0a5c0aa5a69caab0) Thanks [@chh-ay](https://github.com/chh-ay)! - Row and column inserts are held to the document limits. A transaction whose `addRows` or `addColumns` would pass `maxRowsPerSheet`, `maxColumnsPerSheet`, `maxLogicalCellsPerSheet` or, for a dense sheet, `maxDenseCells` is now rejected with a `resource-limit` issue (`sheet-rows`, `sheet-columns`, `sheet-cells` or `dense-cells`) that names the limit, and nothing changes. Before, a sheet could grow past 1,000,000 rows and then fail to load from its own snapshot, and an insert past the 5,000,000 dense-cell limit was a silent `noop`. Insert Row and Insert Column show the limit in the grid's alert.

- [#784](https://github.com/chh-ay/sheetwrite/pull/784) [`6d0eb4b`](https://github.com/chh-ay/sheetwrite/commit/6d0eb4b53efafe8d5977f6ecc39119741dca3247) Thanks [@chh-ay](https://github.com/chh-ay)! - Renaming a sheet to History, in any case, is refused as in Excel, which reserves that name. `validateSheetName` reports it with the new `SheetNameIssueCode` `reserved`. Adding a sheet still accepts the name, so undo, version restore and workbooks from other programs keep a History sheet.

- [#687](https://github.com/chh-ay/sheetwrite/pull/687) [`7e65201`](https://github.com/chh-ay/sheetwrite/commit/7e652018cbee5a927eaeaf8ac54df3294c74d961) Thanks [@chh-ay](https://github.com/chh-ay)! - `setSheetName` returns whether it named the sheet. Like `renameSheet`, it refuses an empty name, a name another sheet holds in any case, and another sheet's id.

- [#1030](https://github.com/chh-ay/sheetwrite/pull/1030) [`2bd100a`](https://github.com/chh-ay/sheetwrite/commit/2bd100a8f2010cfdd94742df5f19cf433112d862) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar's fx label and the shell's status text, with its cell mode, reach 4.5:1 contrast in the light and dark themes. They take the muted text colour (`--sheetwrite-widget-muted`, or the foreground mixed 62% into the background) instead of a lowered opacity, so a host colour for the status is no longer faded further.

- [#1031](https://github.com/chh-ay/sheetwrite/pull/1031) [`54c5ae4`](https://github.com/chh-ay/sheetwrite/commit/54c5ae4134d2d970b4171edf875a553b2337d629) Thanks [@chh-ay](https://github.com/chh-ay)! - On a narrow screen the Add sheet (+) button stays whole and in view. When the sheet tabs and + do not fit, the tab strip scrolls sideways, as Excel's narrow window does: + stays at the strip's right edge, and the active tab scrolls into view beside it. The status keeps its whole word.

- [#932](https://github.com/chh-ay/sheetwrite/pull/932) [`9370965`](https://github.com/chh-ay/sheetwrite/commit/9370965b3fdc3435d72486240a3be547a736014e) Thanks [@chh-ay](https://github.com/chh-ay)! - **Show them** in the notice after a cut over hidden rows also shows the rows Hide Rows hid in the cut and where it landed, not only the rows a filter hides. It is one undo step.

- [#940](https://github.com/chh-ay/sheetwrite/pull/940) [`5afafda`](https://github.com/chh-ay/sheetwrite/commit/5afafdad342a07158d03b896c640fe176846a1f3) Thanks [@chh-ay](https://github.com/chh-ay)! - **Show them**, in the notice after a cut over hidden rows, acts on the sheet of the cut or paste, also after a switch to another sheet. Before, it showed rows on the sheet active at the click.

- [#1063](https://github.com/chh-ay/sheetwrite/pull/1063) [`e1a40e8`](https://github.com/chh-ay/sheetwrite/commit/e1a40e8e7621c429c82a2a83a79773ee92df6018) Thanks [@chh-ay](https://github.com/chh-ay)! - Scrolling sideways does less work per frame, most visibly in Firefox. The canvas reuses the columns still on screen and paints only the ones a scroll brings in, as it already did for rows. While text in view spills into an empty cell or a cell in view has a border, a sideways scroll still repaints the whole canvas, so every frame matches a full repaint pixel for pixel. The screen-reader mirror keeps the cells of the rows and columns that stay in view and only adds and removes the ones that enter or leave, instead of rebuilding or rewriting every cell, and it is laid out on its own (`contain: strict`), so its changes no longer lay out the page around the grid. What the canvas shows and what the mirror holds do not change.

- [#571](https://github.com/chh-ay/sheetwrite/pull/571) [`698c8ae`](https://github.com/chh-ay/sheetwrite/commit/698c8ae546cf11cf40fdf96ce222c1b788800794) Thanks [@chh-ay](https://github.com/chh-ay)! - Snapshot hydration, datasource pages and transaction writes pass a block's text cells to the engine as one UTF-8 buffer instead of one JavaScript string per cell. Results are unchanged.
  
  Removed: the `texts: string[]` argument of `CellStore.setSparseBlock`; pass `textBuf` and `textOffsets`, as `setBlockPacked` takes them, instead.

- [#630](https://github.com/chh-ay/sheetwrite/pull/630) [`b30a7ee`](https://github.com/chh-ay/sheetwrite/commit/b30a7ee367a0fcc5bdfea6a1cc177e29d5c64eb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Resizing a row no longer costs time or memory for every row of the sheet (part of [#625](https://github.com/chh-ay/sheetwrite/issues/625)). Row geometry keeps only the rows whose height differs from the default, so the first resized row of a 1,000,000-row sheet no longer allocates 16 MB. A committed height change, its undo, and a cancelled resize drag update the row index in place instead of rebuilding it. Heights set one row at a time, such as `setRowHeight` in a loop or remote changes arriving one by one, are merged into the index once before it is next read, so setting 100,000 heights one by one takes about 2 seconds instead of 5 minutes. Row positions, hit tests and painted heights are unchanged.

- [#352](https://github.com/chh-ay/sheetwrite/pull/352) [`a1444f0`](https://github.com/chh-ay/sheetwrite/commit/a1444f00af111dd7921130f2e28fd1374a594eee) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep values typed, filled, pasted, or received from collaborators inside a dynamic-array spill. The value blocks the anchor with `#SPILL!`; clearing it restores the array. Preserve source-only undo and redo, and reject child-only cuts before replacing the clipboard. Document spill editing rules and the view-only sort and filter difference from Excel.

- [#1109](https://github.com/chh-ay/sheetwrite/pull/1109) [`965dcaf`](https://github.com/chh-ay/sheetwrite/commit/965dcaf0f897000498f5b6784d1f433ff9b2d115) Thanks [@chh-ay](https://github.com/chh-ay)! - The shell's status bar shows Average and Sum in the number format of the active cell, as Excel does: `Sum: $736,610` for a selection that starts on a `$#,##0` cell. Without a format they stay in Excel's General display, such as `Average: 61384.16667`. Before, they always showed in General.

- [#1123](https://github.com/chh-ay/sheetwrite/pull/1123) [`606b430`](https://github.com/chh-ay/sheetwrite/commit/606b430886853ba74834c1aa4474e1f5c190eb33) Thanks [@chh-ay](https://github.com/chh-ay)! - The shell's status line no longer draws over the sheet tabs or runs out of its row. When the row is too narrow, the tab strip narrows and scrolls first, down to half the row (or its own width, if less). Only then does the status drop whole parts: the selection size first, then the records found and the undo step, then Count, then Average. Sum stays longest, and the cell mode ("Ready") always stays. Screen readers still hear the whole line.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The spreadsheet shell's status bar names a selected row by its sheet row, as the row headers do, under a filter or hidden rows; before, it gave the row's place in the view. `describeSelection(selection, sheetRowOf?)` takes the mapping, such as `grid.sheetRowOf`.

- [#1238](https://github.com/chh-ay/sheetwrite/pull/1238) [`22968a0`](https://github.com/chh-ay/sheetwrite/commit/22968a0aa6220bb540ff71c59da8558d75994dbf) Thanks [@chh-ay](https://github.com/chh-ay)! - A `setSheetMeta` operation whose conditional format has a `stopIfTrue` that is not a boolean is now rejected, as it already was in a snapshot. Snapshots and operations check a conditional format with the same function.

- [#1175](https://github.com/chh-ay/sheetwrite/pull/1175) [`21a79cf`](https://github.com/chh-ay/sheetwrite/commit/21a79cfdc1b273a724c5eda04404565f3741cf67) Thanks [@chh-ay](https://github.com/chh-ay)! - A new store starts faster again: with default limits it no longer copies them, its resource counters are made when first used, it checks the workbook's tables once, and it makes no engine call to set default storage limits or an empty data model. On the paged startup benchmark (1,000,000 rows) the store is now built faster than in 0.6.1.

- [#1167](https://github.com/chh-ay/sheetwrite/pull/1167) [`848acab`](https://github.com/chh-ay/sheetwrite/commit/848acab120e56b4a48b7c4fa373e923e4fe2d68d) Thanks [@chh-ay](https://github.com/chh-ay)! - A new store starts faster. It no longer sends a sheet's spill blockers or hidden rows to the engine when the sheet has none, builds the data validation reads on the first edit that needs them, and resolves its snapshot limits once. On the paged startup benchmark (1,000,000 rows) the store is built about 17% faster than in 0.7.0.

- [#300](https://github.com/chh-ay/sheetwrite/pull/300) [`cfc6d1f`](https://github.com/chh-ay/sheetwrite/commit/cfc6d1fae12c8e3fd6b68db0b93af83a1ccb531e) Thanks [@chh-ay](https://github.com/chh-ay)! - A row or column insert that a sheet cannot hold changes nothing. `addRows`, `removeRows`, `insertCols` and `removeCols` return `false` for a dense sheet that would pass its cell limit or a row count that overflows, and the store rejects the operation instead of moving formulas, charts or metadata for cells that did not move. `addPagedSheet` throws for a chunk size above 1048576 rows.

- [#1344](https://github.com/chh-ay/sheetwrite/pull/1344) [`6109cca`](https://github.com/chh-ay/sheetwrite/commit/6109ccad2da26e57ee2d0ddab61c523bf22e26ed) Thanks [@chh-ay](https://github.com/chh-ay)! - The ribbon, toolbar, sheet tab, context menu, chart and panel rules in the stylesheet now end in a class (or, for a host's `<svg>` icon, in `svg`) instead of an `:is()` list or a bare `:disabled`. Browsers checked those rules against every element they restyled, the cell editor included; now only the elements they can match check them, so opening and committing the cell editor restyles less. Every computed style stays the same.

- [#668](https://github.com/chh-ay/sheetwrite/pull/668) [`a955cb7`](https://github.com/chh-ay/sheetwrite/commit/a955cb71183f0797384dd5d43dd03e476207e661) Thanks [@chh-ay](https://github.com/chh-ay)! - Acknowledging a queued commit costs the same at any queue depth. Before, every acknowledgement moved the rest of the pending queue, so draining a deep offline queue grew with the square of its length.

- [#1079](https://github.com/chh-ay/sheetwrite/pull/1079) [`7b3504a`](https://github.com/chh-ay/sheetwrite/commit/7b3504a2e428db4edb2d6116857ba4fbed95b1ce) Thanks [@chh-ay](https://github.com/chh-ay)! - The sheet-tab bar is one step bigger, the same in the shell and in the grid's own tab bar. The tab names, the ⋯ menu, the + button and the shell's status text use the theme's cell font one step up the type scale (13 px cells give 14 px text), the + and ⋯ icons grow with that text, and the bar is 30 px tall instead of 28 px, with the same padding. The grid area above it is 2 px shorter. The shell's bottom row reads the new `--sheetwrite-tab-font` custom property, which the shell and the grid seed from the theme.

- [#1123](https://github.com/chh-ay/sheetwrite/pull/1123) [`606b430`](https://github.com/chh-ay/sheetwrite/commit/606b430886853ba74834c1aa4474e1f5c190eb33) Thanks [@chh-ay](https://github.com/chh-ay)! - The sheet-tab bar's + and ⋯ icons line up with the tab names. They sat high, centred on their button box. Now their centre is the tab text's optical centre, the middle of the lowercase letters, in the shell's bar and the grid's own bar.

- [#1136](https://github.com/chh-ay/sheetwrite/pull/1136) [`18bd1c3`](https://github.com/chh-ay/sheetwrite/commit/18bd1c3742eb5acb3e521ceea63e5fb1ca4289aa) Thanks [@chh-ay](https://github.com/chh-ay)! - When the sheet tabs do not fit their bar, scroll arrows show at its edges, as in Excel. Each arrow brings the next hidden sheet into view, and the one at the end reached is dimmed. A right-click on either, a long press on a touch screen, or the context menu key (Shift+F10) opens a list of every sheet; choosing one activates it. The arrows have accessible names and tooltips and are at least 24 px, in the shell and in the grid's own tab bar.

- [#830](https://github.com/chh-ay/sheetwrite/pull/830) [`74f7c3c`](https://github.com/chh-ay/sheetwrite/commit/74f7c3c560f80f1707b9532c1d4178024b882af3) Thanks [@chh-ay](https://github.com/chh-ay)! - The command toolbar paints its final row from the first frame. When a command it holds was unavailable, such as Import XLSX with no XLSX add-on, the command was hidden at once but its separator stayed until the next animation frame, and then the items after it moved 7 to 9 px: a layout shift on every page that shows the toolbar. The toolbar now fits its row as soon as a command's availability changes.

- [#783](https://github.com/chh-ay/sheetwrite/pull/783) [`1f40b17`](https://github.com/chh-ay/sheetwrite/commit/1f40b173281d416773558b9daa9c926195f50e60) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo select the cells they change on the active sheet and scroll to them, as in Excel. Undoing a row, column or object edit leaves the selection as it was.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Undo and redo show changes on other sheets, as in Excel. A step that changes cells only on another sheet makes that sheet active and selects the cells, instead of changing them out of sight. Each sheet keeps its selection and scroll position when you switch away and back, a sheet shown for the first time has A1 selected, and clicking a sheet tab gives the keyboard to the sheet, so Ctrl+Z works at once.

- [#913](https://github.com/chh-ay/sheetwrite/pull/913) [`12be563`](https://github.com/chh-ay/sheetwrite/commit/12be5639408dc351479b6a9d8fa5366cee533f05) Thanks [@chh-ay](https://github.com/chh-ay)! - Data validation reads each list source once per check. Before, each list rule read its source again, one cell at a time, for each checked cell, and a typed entry was checked twice. With 300 list rules over a column, one entry read about 20 million cells, and a fill took minutes.
  
  - The grid's check of an entry and the store's check when it is written are one check, as are the checks of a paste that keeps the target's rules. Each reads a source with one window read and compares an entry with a set of its items.
  - A sheet holds at most 1,000 validation rules, exported as `MAX_VALIDATION_RULES`. The XLSX reader drops the rules past it with a `validation-loss` warning. Snapshots past it are refused, and so is an operation that would add a rule past it, from this grid or a peer.
  - A transaction's data validation has a budget, counted in rule tests, list cells read and formula results. A transaction that needs more is refused with a `resource-limit` issue whose `resource` is `"validation-checks"`.

- [#1168](https://github.com/chh-ay/sheetwrite/pull/1168) [`96c3f3c`](https://github.com/chh-ay/sheetwrite/commit/96c3f3cf6dfe689aefb18751b827db7b2a312634) Thanks [@chh-ay](https://github.com/chh-ay)! - Filtering a column by a long list of picked values is faster. The picked values are copied one by one instead of through JSON text, and the transaction measures the copy in one pass. On 100,000 rows, a filter that picks 50,000 values takes about 70% less time.

- [#1227](https://github.com/chh-ay/sheetwrite/pull/1227) [`c3f24ed`](https://github.com/chh-ay/sheetwrite/commit/c3f24edf61628d09a523bb4fa7bf9fa09ebdf962) Thanks [@chh-ay](https://github.com/chh-ay)! - Finding the view row of a data row on a sorted or filtered sheet is faster. `viewRowOf` looked up the sheet's view order before its inverse index on every call; it now goes straight to the index, which exists only while the order does. A lookup on a sorted sheet of a million rows takes about a third less time.

- [#545](https://github.com/chh-ay/sheetwrite/pull/545) [`a3f6eed`](https://github.com/chh-ay/sheetwrite/commit/a3f6eeddd43db9bbad23bb4d73ecef1f850d0f4f) Thanks [@chh-ay](https://github.com/chh-ay)! - In Safari, choosing a hidden sheet from the sheet tabs' Unhide menu now unhides it. Safari does not focus a button when you press it, so the press moved focus out of the menu and closed it before the click. The Unhide menu and the sheet options menu now keep focus where it is during a press, and a custom cell editor stays open when you press one of its own buttons.

- [#356](https://github.com/chh-ay/sheetwrite/pull/356) [`8ebfd62`](https://github.com/chh-ay/sheetwrite/commit/8ebfd62869f3bce4eb86123520ea0e155247707e) Thanks [@chh-ay](https://github.com/chh-ay)! - Write cell formulas with Excel's future-function and local-binding prefixes, including LET, LAMBDA, XLOOKUP, FILTER and SORT, and remove those prefixes on import. Cells and defined names now share the engine converter, including the A1# spill spelling.
  
  Convert each workbook's distinct formulas in one batch instead of crossing the JavaScript-to-WASM boundary for every cell. Reuse an initialized engine or retire a temporary conversion instance. Formula-free workbooks, including workbooks with only range names, do not load an engine.

- [#1331](https://github.com/chh-ay/sheetwrite/pull/1331) [`615d45a`](https://github.com/chh-ay/sheetwrite/commit/615d45a7a39487f59d3d0e8eddf5f4662e63bd75) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading `@sheetwrite/xlsx` without the grid is faster and uses less memory: the codec takes the core values it needs from the internal `@sheetwrite/core/codec` entry point instead of the main entry point, so it no longer loads the grid, the canvas painters and the rest of the UI. A process that only converts or refuses XLSX files loads 83 modules instead of 198.

- [#914](https://github.com/chh-ay/sheetwrite/pull/914) [`39467cc`](https://github.com/chh-ay/sheetwrite/commit/39467ccb6246ac0ad1d8e3cc8598ca01ad856185) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export now marks formulas whose result is an array, such as `=SEQUENCE(3)`, `=FILTER(...)` or `=A1:A3`, as Excel dynamic arrays, so Excel spills them instead of showing `=@SEQUENCE(3)` and one value. Each such cell gets `cm="1"` and `<f t="array">`, and the workbook gets the `xl/metadata.xml` part, as Excel 365 writes them. Exporting a grid also writes each spill's range and the values it shows in the cells it covers. Formulas with one value stay plain, and a workbook without array formulas has no metadata part.
  
  XLSX import reads Excel's dynamic arrays as formulas that spill again, without the cached values of the cells they cover. Legacy array formulas (Ctrl+Shift+Enter, `t="array"` without `cm`) are still kept as text with a warning.
  
  The engines have two new exports for this: `xlsxArrayFormulas` and the `CellStore` method `spillRanges`. Core's `XlsxFormulaEngine` has the matching `arrayFormulas(formulas)`.

- [#645](https://github.com/chh-ay/sheetwrite/pull/645) [`e1aee47`](https://github.com/chh-ay/sheetwrite/commit/e1aee47c3fc41125af446ef8223206ec15e94d55) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export and import skip the external-workbook formula scan for formulas that cannot name another workbook or call a live external-data function. Export of 100,000 formulas is about 6% faster ([#624](https://github.com/chh-ay/sheetwrite/issues/624)).

- [#1066](https://github.com/chh-ay/sheetwrite/pull/1066) [`6d8ed2a`](https://github.com/chh-ay/sheetwrite/commit/6d8ed2ae2754752e924af76e934590e80648ae07) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import parses worksheet XML faster. Text and attribute values are counted against `maxXmlTextBytes` only when they could pass it, and text with only the five predefined XML entities is decoded in one pass. The limits, errors and imported values do not change.

- [#1051](https://github.com/chh-ay/sheetwrite/pull/1051) [`44692b9`](https://github.com/chh-ay/sheetwrite/commit/44692b9f0fe8fa3295aa5d735cef747cd9f0e1fe) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import is faster: the reader checks the snapshot it builds with direct reads instead of proving every field of its own objects again, with the same schema, reference and size checks. Snapshot validation also accepts plain cells without building paths or reading property descriptors a second time. Core gains an internal `@sheetwrite/core/codec` entry point for Sheetwrite's own codecs, with no compatibility promise.

- [#641](https://github.com/chh-ay/sheetwrite/pull/641) [`0e7fcde`](https://github.com/chh-ay/sheetwrite/commit/0e7fcdeeb5fbd27e9f36b13d7448368b5bc2053b) Thanks [@chh-ay](https://github.com/chh-ay)! - Batch XLSX formula conversion now passes one joined string and cumulative UTF-16 ends into the engine and returns only the changed formulas. Unchanged strings stay in JavaScript, which removes the per-formula WASM string transfer cost on XLSX export ([#624](https://github.com/chh-ay/sheetwrite/issues/624)).
  
  Breaking for direct engine callers: `convertXlsxFormulas(sources, exporting)` becomes `convertXlsxFormulas(sources.join(""), ends, exporting, changedIndices)`. Each end is the sum of JavaScript string lengths through that source, so a surrogate pair counts as two units. `changedIndices` is a `Uint32Array` with at least one slot per source; the call returns only the changed formulas and writes their input positions to the front of `changedIndices`. Empty input passes `""` and empty arrays.
  
  Before:
  
  ```js
  const converted = engine.convertXlsxFormulas(sources, true);
  ```
  
  After:
  
  ```js
  let end = 0;
  const ends = Uint32Array.from(sources, (source) => (end += source.length));
  const changedIndices = new Uint32Array(sources.length);
  const changed = engine.convertXlsxFormulas(sources.join(""), ends, true, changedIndices);
  const converted = sources.slice();
  changed.forEach((formula, position) => { converted[changedIndices[position]] = formula; });
  ```
  
  The scalar `formulaToXlsx` and `formulaFromXlsx` exports are removed. Use the batch call with one source, `exporting` set to `true` or `false`, and keep the source when the result is empty. Core's `XlsxFormulaEngine.convert` keeps its array interface.

- [#496](https://github.com/chh-ay/sheetwrite/pull/496) [`380f3d5`](https://github.com/chh-ay/sheetwrite/commit/380f3d5a3fac92da7e0389c099a8f27d91e5b90e) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes the current output of a pivot it keeps in Sheetwrite metadata, such as a pivot over the data model with measures, as cells at the pivot's place with its number formats, so Excel shows the values ([#495](https://github.com/chh-ay/sheetwrite/issues/495)). Sheetwrite reopens the pivot live, removing those cells on import unless another application changed them. The pivot keeps its one export warning, which now says its values were written as cells.

- [#908](https://github.com/chh-ay/sheetwrite/pull/908) [`4e6989c`](https://github.com/chh-ay/sheetwrite/commit/4e6989c522f02db312f4be99696e7c5c3d18900c) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file with a data validation formula longer than 255 characters now opens. Excel keeps these formulas within 255 characters, but other tools write longer ones. The reader drops such a rule with a `validation-loss` warning, as it drops a conditional format whose formula is too long. Before, the whole import failed with "imported invalid workbook snapshot". `@sheetwrite/core` exports the limit as `MAX_VALIDATION_FORMULA_LENGTH`.

- [#1092](https://github.com/chh-ay/sheetwrite/pull/1092) [`b76badc`](https://github.com/chh-ay/sheetwrite/commit/b76badc89481ced587534f2f7f69480d88d9c118) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export takes a `compression` option. The default, `"deterministic"`, keeps the bundled `fflate` codec and the same bytes as before in every runtime. `"native"` compresses with the runtime's `CompressionStream` where it has one: export is faster, the file holds the same parts, but the compressed bytes differ between runtimes.

- [#322](https://github.com/chh-ay/sheetwrite/pull/322) [`487e7f7`](https://github.com/chh-ay/sheetwrite/commit/487e7f7262f7fccd92f3d8a213be8130ce525861) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbook import expands shared formulas in the engine, with its copy rule, the one that paste and fill use (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)). Import still works before `initSheetwrite()`: it borrows an initialized engine or uses a temporary one, as formula conversion does. Expanded formulas change where the old rule differed:
  
  - Whole columns and rows move: a shared `=SUM(A:A)` one column right is `=SUM(B:B)`. Before, it stayed `=SUM(A:A)`.
  - A reference moved past `XFD` or row 1048576 is `#REF!`, as is a range with any corner off the sheet: `=SUM(#REF!)` instead of `=SUM(#REF!:A1)`.
  - A name past the last column, such as `XYZ1`, stays a name.
  
  A shared-formula master that the engine's lexer cannot read has no copy rule. Each other cell of its group then keeps the formula text its writer stored on it, if any, and otherwise the master's text. Import reports an `unsupported-feature` warning for each such cell.
  
  `withXlsxFormulaEngine` in `@sheetwrite/core` replaces the unreleased `convertXlsxFormulas`. It runs a callback with the engine's formula conversion, lexer check and copy rule in one engine session.

- [#1335](https://github.com/chh-ay/sheetwrite/pull/1335) [`efa9ffa`](https://github.com/chh-ay/sheetwrite/commit/efa9ffa33ac37f67c3f39bb01500e9358e6660ed) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel data model whose connection names a worksheet table in another Unicode form, such as "Ä" typed as one character or as "A" with a combining diaeresis, now finds that table, so its relationships are imported. The XLSX reader compares every table name with core's table-name key (NFC, then letter case ignored), which the internal `@sheetwrite/core/codec` entry point now exports.

- [#1131](https://github.com/chh-ay/sheetwrite/pull/1131) [`d5fd97a`](https://github.com/chh-ay/sheetwrite/commit/d5fd97aef4b81146f8f94950f932a49cbd433ba1) Thanks [@chh-ay](https://github.com/chh-ay)! - At zoom, the AutoFilter button, its room to the gridline and to the header text, the list validation arrow, the note marker and the space between cell text and the gridlines scale with the sheet, as in Excel. Before, they kept their 100% size while the text grew. The cell editor keeps the same text padding as the painted cell at every zoom.
- Updated dependencies: @sheetwrite/wasm@0.7.0

## 0.6.1

### Patch Changes

- [#232](https://github.com/chh-ay/sheetwrite/pull/232) [`c29a25a`](https://github.com/chh-ay/sheetwrite/commit/c29a25a65c4ff01ae32ad89fc6b32dde4798ffde) Thanks [@chh-ay](https://github.com/chh-ay)! - Reduce repeated accessibility DOM updates when revisiting loaded datasource pages.
- Updated dependencies [[`1ceb09a`](https://github.com/chh-ay/sheetwrite/commit/1ceb09a7567a99292744d8b4fd459ffc0c73b3fb), [`3df2d80`](https://github.com/chh-ay/sheetwrite/commit/3df2d80d6b670d41ba5b18954befe281694a2ddd)]:
  - @sheetwrite/wasm@0.6.1

## 0.6.0

### Minor Changes

- 81e45e3: Add three cell style fields: `fontFamily` (with the theme font as fallback), `verticalAlign` (`top`, `middle` or `bottom`), and a per-cell `numberFormat` that overrides the column's format; `General` opts a cell out of it. Paint, column auto-fit, snapshots, clipboard and hyperlink styles all honor them, and `isCellFontFamily` exposes the font-name rule. XLSX import and export round-trip all three: a column that mixes number formats keeps each cell's format instead of dropping them, and only fonts other than the workbook default become a cell `fontFamily`.
- 92dcd37: Show and edit cell notes in the grid, as in Excel. Rest the pointer on a cell with a note to see the note in a card (`.sheetwrite-note`). `grid.actions.editNote()` and Shift+F2 (the new rebindable `editNote` keyboard action) open a note editor (`.sheetwrite-note-editor`) on the focus cell: Ctrl or Cmd+Enter or leaving the editor saves the note as one undoable step, empty text removes it, and Escape cancels. `grid.actions.deleteNote()` removes the focus cell's note. The context menu accepts the new `editNote` and `deleteNote` actions.
- d99f762: Add charts to the workbook document. A sheet can hold up to 100 charts in `Sheet.charts`. Snapshots keep the charts in their array order. Each chart is a column, bar, line, area, pie, doughnut or scatter chart. It has up to 32 series, and each series reads cell ranges on any sheet. Use the `setChart` and `removeChart` operations to create, change, move and delete charts. These operations work with undo, sync and snapshots.
  
  Row and column inserts, deletes and moves update chart ranges and anchors. A deleted range becomes `#REF!`. Removing a sheet turns the ranges on it into `#REF!`. Renaming a sheet changes nothing.
  
  `resolveChartView(store, sheet, id)` returns the chart data as plain values: series names, numbers, categories and number formats. It reads at most 10,000 points per range (`MAX_CHART_POINTS`) and marks a longer range as `truncated`. `subscribeChartChanges(store, listener)` calls the listener once per commit with the charts whose data changed. Edits outside every chart range do not call it. Workbooks without charts do not change in speed or memory.
  
  `openChartViews(store)` returns live chart views from the registered chart package. When no package is registered, it throws a `SheetwriteError` with code `optional-backend-unavailable` and operation `chart-view`. Install `@sheetwrite/charts` and import `@sheetwrite/charts/register`. Other packages can register with `setChartViewProviderFactory`.
- b159a35: Show charts over the cells. Each chart floats at its anchor and follows scroll, zoom, row and column sizes, hidden rows and columns, and frozen panes. Click a chart to select it; drag it or its handles to move or resize it; use the arrow keys to move it by a pixel (Shift: by a cell), Delete to remove it, Enter to open its panel and Escape to return to the grid. Each change is one undo step. New `Grid` methods: `getCharts(sheet?)`, `setChart(chart, sheet?)` and `removeChart(id, sheet?)` return the transaction result, and `selectChart(id, sheet?)` selects a chart; new events `chart-select` and `chart-activate`. Hosts that draw charts themselves register a `ChartRenderer` with `setChartRendererFactory`. Without a renderer, a chart shows as a frame with its title. Series colors come from `--sheetwrite-chart-1` to `--sheetwrite-chart-8`.
- b159a35: Reach charts and pivot tables from the ribbon and the context menus. **Insert › Chart** is a split button: the face inserts a column chart, and its menu inserts any of the seven kinds, each with its own glyph. Right-click a chart (or press Shift+F10 or the ContextMenu key on it) for **Edit chart** and **Delete chart**; a read-only grid offers only Edit chart. Right-click a cell of a pivot table's output for **PivotTable Fields**, which opens its field list. The new context-menu action `pivotFields` and `grid.actions.showPivotFields()` do the same from host menus and code. `ContextMenu`'s glyphs follow `config.icons` overrides as before.
- b159a35: Insert and edit charts and pivot tables from the ribbon. **Insert › Chart** makes a chart from the selection and opens the chart panel (kind, ranges, titles, legend). **Insert › PivotTable** asks for a destination and opens the field list, where fields move between Rows, Columns, Values and Filters by drag or by keyboard; selecting a cell in a pivot's output opens it again. The panels open beside the grid with `grid.openPanel()`, which hosts can also use for their own panels. Each change is one undo step. With the default engine, Insert › PivotTable is disabled and says that pivot tables need the full engine. The panel code loads on first use.
- 92dcd37: The toolbar, ribbon, ribbon menus and context menu now draw their command icons from one icon sheet, shipped as `@sheetwrite/core/icons.svg` with its layout in `@sheetwrite/core/icons.json`. The icons follow the text color, so they suit light, dark and High Contrast themes.
  
  Replace icons by glyph name with the new `icons` option (`GridConfig.icons`, type `IconOverrides`). `IconName` and `ICON_NAMES` list the glyph names. To replace the whole set, set the CSS variable `--sheetwrite-icon-sheet` to your own sheet with the same layout.
  
  The default sheet is an inline `data:` URL. If your Content Security Policy blocks `data:` images, serve `@sheetwrite/core/icons.svg` from your site and set `--sheetwrite-icon-sheet: url("/path/to/icons.svg")`.
- 92dcd37: The built-in context menu is shorter and grouped. Cut, Copy and Paste come first, then Insert, Delete and Clear contents, then Row and Column, then Merge, then the note. Insert, Delete, Row, Column and Merge open submenus. Each row shows its command icon.
  
  The menu now works from the keyboard. It takes focus when it opens: Up and Down move, Home and End jump, Enter or Space runs a row, Right opens a submenu, Left or Escape closes it, and focus returns to the grid when the menu closes.
  
  Custom menus can use the same features. `ContextMenuItem.items` makes a row open a submenu, and `ContextMenuItem.icon` sets its glyph. Built-in actions have default icons, and `config.icons` overrides apply. Rows without an `id` now get `data-context-menu-item` set to their action name.
- b6f333c: Add saved pivot definitions and the `getPivots`, `setPivot`, `removePivot`, `getPivotFields`, and `getPivotResult` methods on grids and stores. Validate definitions before changes. Keep pivots in snapshots, undo history, collaboration, and engine memory transfers.
  
  Use the full engine to calculate pivot output. The default engine shows Excel's saved pivot values as read-only calculated output that formulas can read. It reports `saved`, or `unavailable` when no saved values exist. Both engines keep the same saved output in snapshots and collaboration. A `setPivot` call removes saved values. Refuse local writes into pivot output. Row and column edits update sources and anchors; deleting an anchor moves it to the first remaining cell. Undo restores the previous definition and output.
- 9dc3ab1: Add reference-valued `OFFSET(reference, rows, cols, [height], [width])` and `INDIRECT(text, [a1])` in both engines and formula autocomplete. Their results can feed reference-taking functions, `LAMBDA`, `MAP` and the other array helpers, or spill multiple cells; a one-cell result is a plain value, not a spill. Both functions are volatile and recalculate with their dependents after every source-changing edit; runtime dependency cycles return `#CYCLE!`.
  
  `OFFSET` inherits omitted dimensions from its source reference and requires positive height and width. Out-of-grid bounds return `#REF!`; nonpositive dimensions, nonnumeric offsets or a non-reference first argument return `#VALUE!`. `INDIRECT` accepts A1 or R1C1 notation, including relative R1C1 coordinates, sheet-qualified references, defined names and table references. Invalid targets and external workbook references return `#REF!`. Reference text is not rewritten by fill, copy or structural edits. Existing sheet, range and spill limits still apply.
  
  OFFSET and INDIRECT are volatile, as in Excel. The engine does not record the cells they read as graph edges. Each edit recalculates them again, so a moved or edited target always shows. Workbooks without these functions do not pay this cost. `recompute(sheet)` on a sheet with volatile formulas also recalculates the volatile formulas on every other sheet, because Excel recalculates volatile functions for the whole workbook. A reference to another sheet then stays current.
- 03ad409: Add an opt-in Excel-style ribbon (`config.ribbon: true`, or `createRibbon` and `ribbon: true` in the shell) with Home, Insert, Data and View tabs. Groups shrink, then fold into dropdowns, as the grid narrows, and the panel can be hidden to its tab row.
  
  New `GridActions`: `setBorders` (Excel border presets that keep each cell's other sides), `setFontFamily`, `setFontSize`, `stepFontSize`, `setVerticalAlign`, `toggleWrap`, `setNumberFormat`, `stepDecimals`, `mergeAndCenter`, `clearAll`, `autoSum`, `find` and `freezePanes`. `setTextColor` and `setFillColor` now accept `null` for Automatic and No Fill. New `Grid.getFocusCellStyle()`, and command state for `alignTop`, `alignMiddle`, `alignBottom` and `wrap`.
- 0b5cc2d: Add iterative calculation for circular references, as in Excel. The new `setCalculation` document operation sets `{ iterate, maxIterations, maxChange }`. The defaults are the Excel defaults: off, 100 iterations, and a maximum change of 0.001. When iteration is off, a circular reference shows `#CYCLE!`, as before. When it is on, the engine calculates each circular reference again until no value changes by more than `maxChange`, or until `maxIterations` passes are done. A cycle that does not settle keeps the values of its last pass. Formulas that read a cycle calculate once, after it settles. `OFFSET`, `INDIRECT` and volatile functions work inside a cycle, and a cycle that only `OFFSET` or `INDIRECT` closes also iterates.
  
  The setting is undoable and is part of the workbook snapshot as `workbook.calculation`. Snapshots of workbooks with the default setting do not change. XLSX import reads `iterate`, `iterateCount` and `iterateDelta` from `<calcPr>`, and export writes them. The WASM `CellStore` has the new `setIterativeCalculation` method. Core exports `CalculationSettings`, `DEFAULT_MAX_ITERATIONS`, `DEFAULT_MAX_CHANGE` and `MAX_ITERATIONS`.
  
  The engine finds circular references once per recalculation, only when the dependency check finds a cycle, so workbooks without one do no extra work.
- c56a350: The shell's name box selects ranges as Excel's does: type `B2:D9` (or `$B$2:$D$9`) and press Enter. Single cells work as before.
- 0f36fda: Add the Excel reference operators. A space between two references is the intersection operator: `=SUM(A1:C3 B2:D4)` adds the cells that both ranges cover. When the references share no cell, or are on different sheets, the result is `#NULL!`. Spaces around other operators, after commas and before `)` do not change.
  
  A comma inside parentheses that are not a function call is the union operator: `=SUM((A1:A2,C1:C2))`. `SUM`, `COUNT`, `AVERAGE`, `MAX`, `MIN`, `SMALL`, `LARGE` and the other functions that read lists of values accept a union. `INDEX` has the optional `area_num` argument, which selects one area of a union. The new `AREAS` function counts the areas of a reference. A union in a position that needs one range, such as a `VLOOKUP` table, returns `#VALUE!`.
  
  A 3-D reference such as `=SUM(Jan:Mar!B2)` or `=SUM('Jan:Q1 Close'!A1:B2)` reads the same cells on every sheet from the first to the last sheet in tab order. `SUM`, `AVERAGE`, `COUNT`, `COUNTA`, `MAX`, `MIN`, `PRODUCT`, `STDEV.S`, `STDEV.P`, `VAR.S` and `VAR.P` accept 3-D references; other positions return `#VALUE!`. When you insert, move or delete a sheet inside the span, the result changes as in Excel. When you delete or move an endpoint sheet, the formula moves to the nearest sheet inside the span. A rename keeps the formula valid. When every sheet of the span is deleted, the reference becomes `#REF!`. Row and column edits on one sheet do not change a 3-D reference.
  
  The three operators record only the cells they read, so an edit recalculates only the formulas that it can change. A tab move updates the dependencies of the affected formulas only. When a tab move rewrites a 3-D reference, undo restores the original formula text. XLSX import and export keep these formulas as Excel text. The WASM `CellStore` has the new `setSheetOrder` and `sheetSpanFormulaCells` methods; core calls them when tabs are added, moved or restored.
- c56a350: Add `Grid.summarizeSelection()`: Count, Sum, Average, Min and Max over the selected cells the user can see (rows a filter hides are left out), read in bounded chunks between frames and cancellable with an `AbortSignal`. The shell's status line now shows Excel's Average, Count and Sum next to the selection size.
- bcfe991: Add `RAND` and `RANDBETWEEN`, and make volatile formulas recalculate after each edit. `RAND`, `RANDBETWEEN`, `TODAY` and `NOW`, and the formulas that read them, now recalculate in every transaction that changes a cell, as in Excel. Before, they recalculated only when the host called `recalculateVolatile`. A transaction without cell changes recalculates nothing. Workbooks without volatile formulas do no extra work, and the extra work of an edit grows only with the number of volatile formulas and their dependents.
  
  `RANDBETWEEN(bottom, top)` rounds `bottom` up and `top` down. It returns `#NUM!` for an empty interval and `#VALUE!` for a bound that is not a number.
  
  Add `FORMULATEXT`, `ISFORMULA`, `HYPERLINK` and `CELL`. `FORMULATEXT` returns the formula of a cell, or `#N/A` when the cell holds no formula. `HYPERLINK` returns its friendly name, or the link when there is no friendly name; the grid does not open the link. `CELL` supports the info types `address`, `col`, `contents`, `row` and `type`; other info types return `#VALUE!`. Formula autocomplete offers all six functions.
- 5308206: Opening and saving an XLSX file now keeps the parts Sheetwrite does not model: charts, pivot tables, images, VBA projects, customXml, XML maps, data connections, themes and document properties. They are kept as their original compressed bytes in the new `WorkbookSnapshot.workbook.xlsxSource` and written back unchanged. Charts and pivots are dropped with a warning once a cell changes, images once their sheet's rows or columns move, and VBA and customXml always survive. The new `maxPreservedBytes` resource limit (64 MiB by default) bounds the kept data.
  
  Table autofilter rules, sort state, calculated-column formulas and totals-row functions now round-trip through XLSX.
  
  New streaming functions `toCsvStream`, `toTsvStream`, `toXlsxTableStream` and `toXlsxWorkbookStream` return a `ReadableStream<Uint8Array>`, and `fromXlsxWorkbookFile` imports a `Blob` without buffering every part. The existing functions are unchanged.
  
  Import no longer writes the workbook's default font size onto every cell; only cells with a different size get a `fontSize` style.

### Patch Changes

- cbcf0b8: `renderer: "worker"` now works without `workerUrl` in bundled apps. The grid creates its worker with the exact `new Worker(new URL("./worker.js", import.meta.url))` expression bundlers look for, so Vite (and other bundlers that recognize it) build the worker with its imports instead of copying a file whose imports are missing, which made the grid fall back to the main-thread renderer.
- 8d70aae: Package READMEs and API doc comments link to the restructured documentation pages.
- 286ac93: Wrapped text lays out 2.5–3.3× faster in the browser (painting and row auto-fit). Each line's break is now found by searching prefix widths instead of measuring every growing prefix.
  
  Wrapped lines no longer break inside an emoji sequence (such as 👨‍👩‍👧‍👦), a flag or a letter with combining marks: breaks fall between graphemes. Plain Latin text wraps exactly as before.
- ec8e0ee: Skip repaint work for edits that cannot change what the grid shows. On a sheet without formulas, a plain value edit outside the painted window or on another sheet no longer re-reads the visible window, rebuilds the search-match and note indexes, or rewrites the accessibility mirror. An active search now also picks up matches that a value edit adds or removes, without scrolling.
  
  Sheets with formulas or references conservatively rescan an active search after an edit, including edits to off-screen inputs or other sheets. This preserves matches whose computed text changes; it can cost more than the old behavior, which left those matches stale.
- ec8e0ee: Large undo restores the saved range directly from its packed engine snapshot instead of decoding and re-applying a JSON block, and the restore payload sent to listeners and sync is measured once instead of being walked at every layer. In local runs, undo of a 1,000,000-cell clear was 2–6× faster and the memory it added during undo fell from about 310 MiB to about 190 MiB. Undo history now also drops its oldest entries once retained range snapshots pass 256 MiB (about twenty million-cell clears); the newest entry always stays undoable. `restoreRange` now applies the same source, reference and dirty-capacity rules as a packed block write, so a local undo and its replay on another peer give the same state.
  
  The 256 MiB policy uses engine-reported snapshot payload bytes, not total retained process memory. It excludes cloned formula ASTs and JavaScript patch/redo payloads, which remain bounded only by the 200-entry limit.
  
  Formula-free packed writes and restores select their source-free cell loop once per range, avoiding repeated formula-map checks and kind normalization during large imports.
- 78665d3: The ribbon now loads as its own chunk when `config.ribbon` (or the shell's `ribbon: true`) asks for it, so grids without a ribbon no longer download it: about 25 KB less minified JavaScript for every `createGrid` app. The grid reserves the ribbon's height while it loads, so nothing moves when it arrives.
- 60590f9: Keep workbook layout and link text stable when another spreadsheet app saves an XLSX file.
  
  Import cells with no XLSX vertical alignment at the bottom, as Excel shows them. Import centered cells with the Sheetwrite default alignment. Export the Sheetwrite default as centered alignment. This changes how imported Excel cells with no alignment setting appear.
  
  Use the OOXML column width conversion. Keep automatic row heights automatic. Use cell text when a hyperlink has no display text. Export hyperlink colors and underlines in cell styles so other apps can keep them.
  
  Native fixture widths now match what Excel shows. Remove the old extra 5 pixels. The changed widths, in pixels, are: 19 → 14, 25 → 20, 26 → 21, 40 → 35, 44 → 39, 52 → 47, 53 → 48, 60 → 55, 64 → 59, 78 → 73, 85 → 80, 86 → 81, 94 → 89, 107 → 102, 114 → 109, 116 → 111, 119 → 114, 132 → 127, 154 → 149, 156 → 151, 162 → 157, and 171 → 166.
  
  Keep explicit cell font colors and underline settings when a hyperlink has no style. Use the default link look only for font properties the cell does not set.
- c0f9c00: Reconcile displayed rows, selection, and scrolling before change listeners run when transactions, remote operations, or undo/redo change filters, sorting, hidden rows, or row groups, including structural edits that clear a query. Keep filtered row geometry bounded when row heights change or a sheet is activated.
- 92dcd37: The ribbon's View › Zoom group is one stepper, Zoom Out, the zoom percent and Zoom In. Select the percent to return to 100%; at 100% it is disabled. Its accessible name starts with the shown percent, for example "120%, zoom to 100%", so voice control can target it by its visible text.
  
  The find and replace bar uses one field style for both fields, with its own focus ring, and shows the match count inside the find field. The Previous, Next and Close buttons have accessible names, and the replace-all button reads "Replace all".
  
  Several command icons are clearer at 16 px: row, column, freeze and merge icons no longer draw a full frame, vertical alignment uses arrows, and Comma Style shows ",00".
- 3bdb073: The packages are smaller to install. The code is not minified and stays readable.
  
  - `@sheetwrite/core` is 1.83 MB → 1.55 MB unpacked (387 KB → 350 KB packed), with 214 → 157 files.
  - The packages publish only the type declarations that their entry points use. Core no longer ships 57 internal declaration files (117 KB), and `@sheetwrite/xlsx` no longer ships 8. You cannot import these files through the package `exports`, so no types change.
  - The published JavaScript uses 2-space indentation instead of 4. This saves 155 KB in core and 20 KB in `@sheetwrite/xlsx`.
  - `@sheetwrite/wasm` and `@sheetwrite/formulas` no longer publish `pkg/sheetwrite_wasm_bg.wasm.d.ts` (14 KB each). No entry point refers to it, and `sheetwrite_wasm.d.ts` has the same types.
- ec8e0ee: Make each local commit cost the same at any offline queue depth. `SyncCoordinator` no longer walks every pending commit to pick a base version or report its state, so 10,000 queued edits no longer slow the next one down.
- bcfe991: `TODAY` and `NOW` now read the clock once in each recalculation, as in Excel. Every `TODAY` and `NOW` in one recalculation uses the same time. Before, they used only the time from the last `recalculateVolatile` call. `recalculateVolatile(date)` still uses the time you give it, until the next edit.
- 2984b0b: XLSX import now builds the snapshot cells while it reads the worksheet rows, so each cell has one representation in memory instead of two. Restoring Sheetwrite sidecar fields now indexes only the sidecar cells, not all cells. Snapshot validation now finds duplicate cells with sorted numeric keys instead of a set of text keys, builds cell paths only for cells that fail, and counts the bytes of integers without making text. Validation results are the same. On generated 200,000 × 8 and 1,000,000 × 8 workbooks, over seven interleaved rounds for each side, the median import peak RSS went from 1,095 MiB to 800 MiB and from 5,061 MiB to 3,352 MiB (buffered). With `fromXlsxWorkbookFile`, it went from 1,112 MiB to 779 MiB and from 4,475 MiB to 3,336 MiB. The highest candidate run was lower than the median baseline run in all four cases, and the median import time decreased by about 20%.
- Updated dependencies [34bdcba]
- Updated dependencies [34bdcba]
- Updated dependencies [8d70aae]
- Updated dependencies [9dc3ab1]
- Updated dependencies [34bdcba]
- Updated dependencies [b6f333c]
- Updated dependencies [0b5cc2d]
- Updated dependencies [ec8e0ee]
- Updated dependencies [34bdcba]
- Updated dependencies [0f36fda]
- Updated dependencies [957b82f]
- Updated dependencies [3bdb073]
- Updated dependencies [bcfe991]
- Updated dependencies [bcfe991]
- Updated dependencies [064fe74]
  - @sheetwrite/wasm@0.6.0

## 0.5.4

### Patch Changes

- cb8a609: Remove `sourceMappingURL` comments that pointed to source map files the packages do not publish. Debuggers and bundlers no longer try to load missing maps.
- Updated dependencies [aba7c92]
  - @sheetwrite/wasm@0.5.4

## 0.5.3

### Patch Changes

- 885b764: Package READMEs show npm, pnpm, Yarn, and Bun install commands, and the core and WASM READMEs explain how to select the full formula engine.
- 222a3f8: Publish readable JavaScript again. 0.5.2 removed whitespace from the published files, so stack traces pointed into one long line and the code in `node_modules` was hard to read and debug. Your bundler still minifies your app build. Module paths, exports, and type documentation do not change.
- Updated dependencies [885b764]
- Updated dependencies [222a3f8]
  - @sheetwrite/wasm@0.5.3

## 0.5.2

### Patch Changes

- e09f014: Reduce peak memory during CSV import by reusing parsed arrays for visible columns.
- f836aba: Key combinations with Shift or Alt and a digit or symbol now run. For example, `"Mod+Shift+1"` runs when the browser reports `!` for Shift+1. Letters and digits keep their meaning on other keyboard layouts.
- 2e4231c: Remove comments and extra whitespace from published JavaScript to reduce package download and installed sizes. Keep module paths, exported names, type documentation, and WebAssembly binaries unchanged.
- Updated dependencies [2e4231c]
  - @sheetwrite/wasm@0.5.2

## 0.5.1

### Patch Changes

- 1f50d09: Built-in toolbar, context-menu, and find buttons show busy state while commands run and show errors when commands fail. Repeated starts of a pending command are ignored. Blocked clipboard access shows a recovery message.
  
  `GridActions.exportXlsx()` returns a promise that never rejects. Built-in export failures show an alert and emit `export-error`; the event format can be `"csv"` or `"xlsx"`. Direct `Grid.exportXlsx()` calls still reject on failure.
- 7d9b52a: Add checked API examples and links for grid setup, data, synchronization, framework components, engine selection, and XLSX import and export.
- edb091d: Add declarative keyboard bindings, custom key combinations and platform-aware shortcut labels. Context menus and toolbar titles use the same bindings.
  
  API change: a key combination is a string such as `"Mod+Shift+K"` or `"Ctrl+Alt+Delete"`, or an object such as `{ key: "k", mod: true, shift: true }`. `Mod` is Command on macOS and Control elsewhere; `Ctrl` and `Meta` are always literal. `ContextMenuItem.shortcut` accepts a bound action name, such as `"copy"`, or a key combination. Replace free-text shortcut hints with one of these forms. Use `config.keyboard.bindings` to change or disable an action's keys.
  
  A context-menu item with a key combination and an `onClick` now runs `onClick` when the grid has focus and the user presses that combination. A combination with `Mod`, `Ctrl` or `Meta` also works in the inline editor. Two commands with the same combination throw a `SheetwriteError` with code `shortcut-conflict`; a malformed combination throws `invalid-shortcut`.
  
  Document `highlightCells(null)` to clear temporary highlights. Update showcase menus for their tasks. The Vanilla "Highlight cell" menu item now applies a cell fill, so Undo removes it, and the same item clears it.
- Updated dependencies [7d9b52a]
- Updated dependencies [c8db125]
  - @sheetwrite/wasm@0.5.1

## 0.5.0

### Minor Changes

- be6b618: Restore large cleared ranges with a lossless `restoreBlock` document operation. If compact encoding still cannot fit, split restores into an atomic multi-version batch. Undo remains one history step and one change event. Each version keeps the default 8 MiB payload limit.
  
  Add optional `PersistenceAdapter.commitBatch`, batch positions on `VersionedOperation`, and durable version operation counts. Servers must apply and publish all members or none. Peers wait for every member before applying the batch. Batches have fixed ceilings of 16 versions and 64 MiB.
  
  Validate compressed values, formulas, references, styles, and envelope fields before mutation. A restore block can decode to at most 64 MiB of JSON and 4,000,000 cells. Hosts must support `restoreBlock` and batch metadata before accepting new clients. Snapshot schema version 1 and host transaction results do not change.
  
  Core now depends on `fflate` 0.8.3 for the `restoreBlock` DEFLATE codec. It is the same pinned version that `@sheetwrite/xlsx` uses. Core still does not depend on `@sheetwrite/xlsx`.
- a9a3c5f: A Grid with `presentation: "data-grid"` shows only its own columns. Before, it added empty, unnamed columns until the grid filled its host width, as a spreadsheet does, and typing into them created cells with no column. A spreadsheet still fills the width. To keep empty columns in a data grid, set `minColumns`.
- 9915236: Add `releaseEngineMemory()`. Call it when the app is idle, for example after a large clear or after a big sheet closes. It moves every live store into a fresh WASM instance and lets the browser free the old instance's memory, which a WASM instance never gives back by itself. Cached formula results, loaded datasource pages, unsaved edits and undo/redo history move with the stores. If any store cannot move, all stores stay on the old instance and nothing changes. The returned report gives the WASM bytes before and after and the pause.
  
  After a three-column, million-row sheet is cleared down to ten rows, WASM memory drops from 173 MiB to 38 MiB, the size of a freshly built store with the same content. Release never makes WASM memory larger. The pause grows with the live data: about 50 ms in that case, and up to about 270 ms when undo history for the cleared million rows is kept.
  
  Both engine loaders can create independent instances from shared compiled code. For direct engine use, `load()`, `isLoaded()`, `initSync()` and the synchronous exports keep working. The default engine grows by about 9 KB (Brotli).
  
  **Breaking:** core now owns its own engine instance, so `await initSheetwrite()` is required before you create a Grid or a `SheetwriteStore`. Calling only `load()` from `@sheetwrite/wasm` or `@sheetwrite/formulas` no longer initializes core; the error message now says so. Apps that already call `initSheetwrite()` need no change.
- b8dbb50: Add `@sheetwrite/formulas`, an optional full formula engine. It is the same Rust engine as `@sheetwrite/wasm`, built with more functions, and it has the same API and loaders. The full engine is a separate build: it adds nothing to the function set or binary of the default `@sheetwrite/wasm` engine.
  
  - Select the full engine one time, before the app creates a grid or a store: `import * as formulas from "@sheetwrite/formulas"; await initSheetwrite(undefined, formulas);`. A call that selects a different engine after this rejects. Calls without an engine keep the selected engine, so framework adapters work with both engines.
  - The full engine adds 36 statistical distribution functions: `NORM.DIST`, `NORM.INV`, `NORM.S.DIST`, `NORM.S.INV`, `T.DIST`, `T.DIST.2T`, `T.DIST.RT`, `T.INV`, `T.INV.2T`, `CHISQ.DIST`, `CHISQ.DIST.RT`, `CHISQ.INV`, `CHISQ.INV.RT`, `F.DIST`, `F.DIST.RT`, `F.INV`, `F.INV.RT`, `BINOM.DIST`, `POISSON.DIST`, `EXPON.DIST`, `GAMMA`, `GAMMALN`, `GAMMA.DIST`, `GAMMA.INV`, `BETA.DIST`, `BETA.INV`, `LOGNORM.DIST`, `LOGNORM.INV`, `WEIBULL.DIST`, `CONFIDENCE.NORM`, `CONFIDENCE.T`, `STANDARDIZE`, `FISHER`, `FISHERINV`, `PHI`, and `GAUSS`. They use the Excel argument rules and error values.
  - Formula assist suggests only the functions of the selected engine. With the default engine, these functions return `#NAME?`.
  - In this release, the full engine binary is 1,160,345 bytes (344,260 bytes with Brotli) and the default engine binary is 876,918 bytes (256,150 bytes with Brotli).
- a767c8b: Add `SyncCoordinator.recoverConflict()`. After a base-version conflict, it recovers on the live Grid without a reload when the pending work and the server versions it did not see change different cells and sheets, and neither side inserts, deletes, or moves rows or columns. It applies the missed server versions, moves the pending queue onto the server head, keeps undo history, and emits a `recovered` event; call `flush()` to resend. In every other case it returns `reload-required` with a `SyncConflictReloadReason` and changes nothing, so the host reloads as before.
- 73cb52a: Reuse decoded compressed restore blocks during synchronous transaction application and row projection, while revalidating payloads changed by host callbacks. Large-clear undo uses its already materialized block without decompressing it again. Rebase decodes each restore once across structural edits and serializes it once when complete. Document operations and change events retain their existing wire format.
- e6b6dbb: Share adapter initialization, reset classification, Grid generation publication, and retirement through `createAdapterGridController` in `@sheetwrite/core/adapter`. Apply pending live options before readiness, retire a new Grid when publication or readiness callbacks throw, preserve first-source loader diagnostics without replacing healthy Grids, and treat omitted and canvas renderers as the same input.
- bc7bc53: Reclaim obsolete text after committed edit transactions when dead storage exceeds the collection thresholds. History snapshots own their text, and raw string IDs and worker frames carry a pool epoch so caches remain correct after collection. Explicit string compaction now also reclaims unreachable text.
- 59e8d1a: Show the real default colors in the toolbar color swatches. Before, the text color and fill color swatches always showed black until the user picked a color. Now they show the grid theme's text and cell background colors, and they follow theme changes until the user picks a color.
  
  Add `grid.getTheme()`, which returns a copy of the base theme, and the `theme-change` event, which the Grid emits after `setTheme` or `replaceTheme`.

### Patch Changes

- a490186: Row projection keeps a bounded window of recent transaction IDs and local operation fingerprints. Each window defaults to 8,192 entries. Set `maxRecentTransactions` in `createRowBridge` to a positive safe integer to change the limit. Hosts that apply local echoes directly must deliver them before their identities leave this window. The bridge reuses identity entries and removes the oldest entry without a scan.
- b2379eb: Fill, Replace all, formatting across merged cells, merging cells, and deleting a sheet now read old cell values in bulk and write with one range operation, instead of one engine call and one operation per cell. Undo capture for multi-cell edits reads in bulk too. In local alternating comparisons, fill took 66–71% less time from 1,000 to 100,000 cells, Replace all 35–50% less, formatting a 4,096-cell selection across merges 52% less, merging cells 41% less, and deleting a 100,000-cell sheet 85% less. Events, undo results, and sync operations stay the same. Sheets with validation rules or protected ranges keep one operation per cell, so policy issues still name each cell.
  
  Fill and Replace all now send one range operation instead of one operation per cell, so the `maxOperations` transaction limit (10,000 by default) no longer rejects them when they cover more than 10,000 cells, as paste already worked. The `maxEncodedBytes` limit still applies.
- fca4622: Read selection styles and detailed clear events in batches, and avoid repeated paged dirty-state reads for large sparse edits. In local alternating comparisons, a 4,096-cell toolbar summary took 52% less time, detailed clears of 10,000–100,000 cells took 69% less time, and acknowledging a 10,000-cell sparse edit without a stored revision took 25% less time.
- ed66b6d: Faster large edits, scrolling and collaboration paths. Results are unchanged; numbers are medians from alternating runs.
  
  - A large `setBlock` measures its payload once per commit instead of three times: a 1,000,000-cell block write is 60% faster (1,364 ms to 545 ms), 50% faster with detailed change capture.
  - Number and date cells reuse their formatted text, and wrapped text stops laying out lines that cannot be drawn: wrapped-text scrolling is 39% faster and number-format scrolling 14% faster.
  - Inserting rows with a row bridge checks duplicate IDs with a set: inserting 10,000 rows into 1,000,000 fell from 34.7 s to 5 ms.
  - Framework adapters subscribe to command state only while a command-state handler exists, so selection skips the per-cell summary otherwise (24% faster selection without a handler).
  - Rebasing operations no longer clones them a second time (98% faster for a large block), and sparse writes skip validation rules outside the written area (22% faster with 100 unrelated rules).
  - A search highlight or note on a partly visible top row is no longer dropped, and a command-state handler installed inside a selection or change callback now receives the following emission.
- 11e9336: Keep calculated formula values and spill output separate from written cell sources. Hydrating a source into spill output now preserves the source and reports `#SPILL!`; paged formulas request unknown spill destinations as calculation prerequisites. History captures source cells rather than calculated output, including fallback history for custom stores.
  
  For direct `CellStore` users, finish staged edits or page loads with `commitSources()`, which completes recalculation and collects eligible string-pool garbage after local edits. Page loads retain the existing deferred-collection policy. This replaces `endMutation()`, `endPageLoad()`, and `recomputeChanged()`. `admitSourceRange()` checks spill admission in Rust without transferring an owner window.
  
  Bulk source loads invalidate calculated output once per range, avoiding per-cell spill teardown and redundant dirty-cell tracking before whole-sheet recalculation.
  
  Formula range evaluation decodes literal source payloads directly, keeping calculated-overlay resolution off literal scans while retaining source precedence for spill output.
  
  Calculated errors share the same tagged overlay slots as other formula results, avoiding a separate error hash table and its per-result allocation and lookup costs.
  
  Engine memory release transfers calculated overlay slots and spill ownership independently of source storage, preserving cached volatile values, calculated errors, blocked spills, and compact undo history without recalculation.
- 26a3552: Keep row and column resize previews out of the document until release, then record one undoable change. Cancel active pointer gestures on sheet, view, structure, or read-only changes and ignore other pointers during a drag. Keep all editors bound to their original document cell through sorting and filtering. Notify selection changes before edit-begin, prevent reentrant handlers from reopening stale editors, and leave selection unchanged when a fill is rejected.
- 0f4b9da: Reduce transaction admission work when counting encoded JSON bytes. Count plain ASCII runs together, encode finite number lengths without JSON serialization, and check own `toJSON` properties without allocating descriptors. Keep byte counts, resource limits, and invalid-input checks unchanged.
- d1d34b9: Allow row insertion and layout refresh to grow an admitted grid beyond the default snapshot row limit. Snapshot validation and direct workbook construction continue to enforce their configured resource ceilings.
- cf1a10c: Load the off-screen cells that visible formulas read. With a windowed datasource, a formula that read a column outside the visible columns showed `#LOADING!` forever, because nothing requested that column for those rows. The Grid now asks the engine which same-sheet cells the visible formulas read, including cells reached through other formulas, and loads them with the window. A cell budget equal to the prefetch byte limit bounds this work, so a whole-column read cannot make one window load the full column. Reads from other sheets are not loaded.
  
  `CellStore` in `@sheetwrite/wasm` adds `formulaReadBands`.
- 48be92d: `MemoryPersistenceAdapter` commits are faster on large documents. Each document keeps one live store, so a commit applies its transaction instead of rebuilding the whole workbook from a snapshot, re-exporting it and copying it. With a 110,000-cell document, a one-cell commit no longer blocks for about 450 ms. `load` and conflict responses export a fresh snapshot on demand. A rejected or aborted commit, including a failed member of an atomic batch, still leaves the document unchanged.
- ef2b0f5: Negative numbers put the minus sign before a currency prefix, as Excel does.
- 2c03528: Scrolling a large search result no longer walks every match on each repaint. Search
  highlights and note indicators are indexed by view row and rebuilt only when the matches,
  notes, view order or geometry change, so a repaint touches just the rows the viewport
  covers. Header hover resolves the previous visible column from the column index instead of
  scanning the column list, and a legacy DOM cell renderer that only moved keeps the
  accessibility and interactivity semantics it already installed.
- 2b5f1eb: Faster bulk loading through packed block writes.
  
  - **Breaking for direct `@sheetwrite/wasm` users:** `CellStore.setBlock` is removed. Use `CellStore.setBlockPacked`, which takes the text of every string cell as one UTF-8 buffer plus byte offsets instead of one JavaScript string per cell. `setColumnBlockPacked` takes the same input in column-major order. Code that uses Sheetwrite through `@sheetwrite/core` or a framework adapter needs no change.
  - New engine exports: `setBlockPacked`, `setColumnBlockPacked`, `loadedSpans` (loaded row runs of one column) and `cellSnapshots` with its `CellSnapshot` result (packed old values for detailed change events).
  - Core loads columnar data column by column without a row-major copy, reads old values in bulk when detailed change capture is on, and reconciles paged residency with one call per column.
  
  Measured in alternating runs: loading 100,000 to 1,000,000 rows is 26–35% faster, number-only loading is 56–59% faster, a detailed-capture block write is 10% faster, and revisiting an evicted paged band needs 108 residency checks instead of 1,026.
- cb12daa: Fix pasting across hidden columns. Paste into the visible columns, leave hidden cells unchanged, and undo the paste in one step.
- 4d4b204: Keep sheet tab scrolling inside the tab strip. Mounting a workbook no longer scrolls the surrounding page. Keyboard navigation still reveals the selected tab.
  
  The sheet options menu now stays open when another part of the page scrolls. It still closes when a scroll moves the options button. Before, any scroll on the page, such as a growing event log, closed the menu and dropped keyboard focus.
- be093cd: Fix `rebaseDocumentOperations` for pending work with more than one operation. Each server operation is now moved past the earlier local operations before it is compared with a later one. Before, an edit written after a local row or column insert or delete could land on the wrong row, and an edit to a row the server deleted could be written onto a different row instead of returning a `structural-overlap` conflict. A pending move that reorders cells a server operation targets now returns an `unsupported-structural` conflict.
- 43b0e9c: Keep undo and redo correct after remote row and column changes. `Grid.applyRemoteOperations`, which `SyncCoordinator` uses for every remote version, now moves undo and redo entries past remote row and column inserts and deletes, as local ones already did. Before, undoing a local edit after a collaborator inserted or deleted rows above it wrote the old value onto a different row and left the edit in place. An undo entry whose row a collaborator deleted no longer changes any other row.
- 7221484: Report an undo that is too large instead of failing silently. When the data that an undo restores is above the transaction limits (`maxEncodedBytes` or `maxOperations`), `grid.undo()` changes nothing. The Grid now emits `mutation-rejected` with the `resource-limit` issue and removes that entry from the undo history, so older edits can still be undone. Before, the Grid sent no event and kept the entry, so every later undo failed the same way. Large restores first use the compact `restoreBlock` encoding and atomic batches, so this applies only to an undo that still exceeds those ceilings.
- b54b29a: Keep row numbers below the column header. When the top row was scrolled partly under the header, its number painted into the header's top-left corner. Row numbers now clip at the header edge, like cell text.
- e725d98: Support spill references such as `A1#`. A spill reference refers to the current spill of its anchor cell and follows it when the spill changes size. It returns `#REF!` when the anchor holds no spill. Row and column edits move the reference with its anchor. XLSX import and export convert it to and from `_xlfn.ANCHORARRAY`.
- eb1c786: Faster CSV import and workbook snapshot validation.
  
  - CSV import writes each parsed record straight into its target columns instead of building an intermediate string grid. Plain fields are one slice of the input, and imported values are converted without building a temporary cell value. Over 200,000 rows by 10 columns, a same-process A/B measured a 52% median improvement (493 ms to 239 ms). The parsed values are unchanged.
  - Snapshot validation builds an error path only when it reports a problem, instead of formatting one for every property it checks. Error paths and messages are unchanged.
- fdc14ce: A theme change now also repaints the built-in toolbar, find bar, and context menu. Before, `setTheme` and `replaceTheme` updated only the canvas, so after a switch to dark these widgets kept the light colours.
- 99435f8: Keep painted and frozen cells resident during unrelated bulk reads. Load the same-sheet formula dependencies of frozen cells and reached merge anchors, and retain the bounded formula closure while its window is visible. Give bulk reads transient pins separate from viewport protection and caller-owned WASM `pinRange` pins.
- Updated dependencies [a320510]
- Updated dependencies [f25513a]
- Updated dependencies [0241abd]
- Updated dependencies [837eb95]
- Updated dependencies [1240c84]
- Updated dependencies [ed66b6d]
- Updated dependencies [9915236]
- Updated dependencies [c6674f9]
- Updated dependencies [d137ff0]
- Updated dependencies [7f73dc7]
- Updated dependencies [b771aa0]
- Updated dependencies [ddaac0d]
- Updated dependencies [11e9336]
- Updated dependencies [d63ac3d]
- Updated dependencies [cf1a10c]
- Updated dependencies [2b5f1eb]
- Updated dependencies [64aebd9]
- Updated dependencies [2dcfc2e]
- Updated dependencies [2c26d4c]
- Updated dependencies [11e8edd]
- Updated dependencies [e725d98]
- Updated dependencies [5bdff6a]
- Updated dependencies [bc7bc53]
- Updated dependencies [99435f8]
  - @sheetwrite/wasm@0.5.0

## 0.4.0

### Minor Changes

- 41f6749: Remove the unsupported `cloneCellHyperlink` and `createHyperlinkId` root exports. Hyperlink behavior remains available through the documented grid APIs.

### Patch Changes

- 8457eca: Fall back observably to the main-thread renderer when a paint worker cannot initialize, cannot create a 2D context, or loses its context. The public worker acknowledgement type now includes `ready` and `fatal` lifecycle messages.
- dac694a: Re-rasterize the grid when a window moves between displays with different pixel densities instead of remaining blurry or oversized until the next interaction.
- 0e09ecc: Share cell-kind wire tags across the store, window reader, and paint worker to prevent internal WASM contract divergence.
- 41f6749: Exclude generated source maps from the published package while retaining JavaScript, declarations, styles, and unchanged browser runtime output.
- 41f6749: Pack visible-window numeric, kind, style, string-index, and conditional-format data into one validated transfer buffer, reducing ordinary window reads from seven output allocations to one.
- 41f6749: Compare render state with allocation-light scalar snapshots instead of rebuilding composite signature strings on every frame.
- 55b1f35: Stop exporting implementation-only helpers and types from internal modules, and gate package workspaces against new unused internal exports.
- b225783: Keep cached worker-renderer views valid across repeated paints so scrolling no longer produces blank or stale regions.
- 41f6749: Keep paged transaction admission and reference accounting isolated from dense store initialization while preserving existing resource limits.
- ce1e404: Keep uniform row geometry allocation-free until a custom row height requires dense indexing.
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
  - @sheetwrite/wasm@0.4.0

## 0.3.1

### Patch Changes

- Correct the core package release metadata and package-specific changelog without changing runtime behavior.
- Updated dependencies
  - @sheetwrite/wasm@0.3.1

## 0.3.0

### Minor Changes

- e551eb0: Introduce the canonical `SheetwriteError` envelope and stable error codes across initialization, data sources, rendering, persistence, synchronization, collaboration, and import/export boundaries, with serialization-safe context and explicit retryability.

## 0.2.0

### Minor Changes

- 6ed7572: Harden collaboration, persistence, paged datasource, snapshot, and spreadsheet interchange boundaries; add bounded XLSX import/export with independent producer coverage; improve large-dataset cache behavior and browser rendering; and ship complete framework, database, collaboration, interoperability, and performance showcases.
- 87fadb7: Strengthen collaboration recovery, bounded persistence and paging, snapshot resource enforcement, and framework adapter contracts.

  Replace the optional XLSX implementation with a bounded OOXML codec, broaden workbook fidelity and producer conformance, and add deterministic performance evidence.

  Ship searchable capability-owned evaluation surfaces for framework integration, database lifecycle, collaboration, interoperability, and million-row performance.

### Patch Changes

- Updated dependencies [6ed7572]
- Updated dependencies [87fadb7]
  - @sheetwrite/wasm@0.2.0
