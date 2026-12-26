# @sheetwrite/queries

## 0.9.0

### Minor Changes

- [#2113](https://github.com/chh-ay/sheetwrite/pull/2113) [`5767541`](https://github.com/chh-ay/sheetwrite/commit/57675417c60e8ba3df2531486d5ac18f3520897f) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import no longer drops part of a query. A replacement value, culture, sort order, column list or any other argument that a saved query cannot hold now keeps the query as text and names the function in `unsupported`. Before, the query was imported without it and could give other rows than Excel.
  
  More queries import: two columns that swap names, a join after a rename, a group total named after a renamed column, a filter on a logical column (`each [Paid]`), and joins to queries with names such as `type` or `[#1](https://github.com/chh-ay/sheetwrite/issues/1) rates`.
  
  - `PowerQueryImport` has a new `losses` list. It names imported queries that refresh differently in Sheetwrite than in Excel, for example a whole-number column, which Excel rounds. XLSX import reports each as a `query-loss` warning. A custom Power Query codec may leave the list out.
  - Query filters have a new predicate, `{ kind: "isTrue", column }`, written `Paid is true` in the query panel.
  - CSV and JSON sources may start with a byte order mark, which Excel's "CSV UTF-8" format writes.
  - Semi and anti joins export as `Table.NestedJoin`, so Excel returns only the columns of the kept side.
  
  Two results change to match Excel:
  
  - `onError: "null"` also turns errors that the column already had into null.
  - Mixed values in keys, `min` and `max` order as dates, date/times, numbers, logicals, then texts.

- [#2421](https://github.com/chh-ay/sheetwrite/pull/2421) [`7543c26`](https://github.com/chh-ay/sheetwrite/commit/7543c269b93e921efd0f572e22e69295932cc61c) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import and export report more of what differs from Excel:
  
  - A query that joins a missing query, or that has a step which can't run, exports as an error with the reason. Before, the export left out the join, so Excel showed rows that the join would have removed.
  - Import names a type conversion that Excel does in another way in `losses`, as the export already did. For example, Excel reads the text `1,234.50` as a number, and Sheetwrite gives a conversion error.

- [#2390](https://github.com/chh-ay/sheetwrite/pull/2390) [`b5797f7`](https://github.com/chh-ay/sheetwrite/commit/b5797f79fda78362cfbb3d81a60f72218ca880e9) Thanks [@chh-ay](https://github.com/chh-ay)! - Queries run faster: over 10,000 and 100,000 rows, joins and groups take about a quarter less time, and filters 13% less. The WebAssembly file of `@sheetwrite/queries` is 12 KB larger, compressed.
  
  `@sheetwrite/queries` now takes the same queries that a workbook can save, also when you run them without a workbook. What was allowed only there is refused:
  
  | | Before | Now |
  | --- | --- | --- |
  | Conditions inside one another | 64 levels | 48 levels |
  | Id or name of a column | any length | 1 to 255 characters |
  | Text to compare with | any length | 32,767 characters, as many as a cell holds |
  | Columns of a source | any number | 1 to 16,384 |
  | Half an emoji in a name or a text, as after a `slice` in the middle of it | found nothing | refused |
  | A count of rows that also names a column, written as Power Query | wrote a query that Excel can't run | refused, as when you run it |
  
  - **Power Query import:** a query whose web address holds a user name or a password, or is longer than 255 characters, stays text and is listed as unsupported. A workbook could not save it.
  - A definition that is not valid fails with the diagnostic `definition`, also for a CSV delimiter, which had `csv-options`. A column id or name that is not allowed fails with `column-name`.

### Patch Changes

- [#2164](https://github.com/chh-ay/sheetwrite/pull/2164) [`abab42b`](https://github.com/chh-ay/sheetwrite/commit/abab42b4558b9083e032dd581a3b63b16b71660a) Thanks [@chh-ay](https://github.com/chh-ay)! - Growing a sheet at its end no longer changes formulas. `=SUM(A1:A100)` on a sheet of 30 rows became `=SUM(A1:A110)` when a paste, a pivot table, a query or `insertRows(30, 10)` added 10 rows below the last one; it now stays as written, also after undo and after restoring an older version.
  
  The operations `addRows`, `removeRows`, `addColumns` and `removeColumns` have a new option `atEnd: true` for this. Without it, references follow as before. With it:
  
  - An operation that isn't at the sheet's end is refused.
  - Rows or columns that hold data aren't taken away. So undoing "add rows" is refused, with the address of the cell, while someone else's data is in the last rows. Before, that data was deleted.
  
  `@sheetwrite/wasm` has `resizeRows` and `resizeColumns`.

- [#2346](https://github.com/chh-ay/sheetwrite/pull/2346) [`ce1cd90`](https://github.com/chh-ay/sheetwrite/commit/ce1cd90503750fb25da6d5de7c150e9dace95de5) Thanks [@chh-ay](https://github.com/chh-ay)! - The engines are built with Rust 1.101.0 (was 1.100.1). No API change, and formulas give the same results.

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
- Updated dependencies: @sheetwrite/core@0.9.0

## 0.8.1

### Patch Changes

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.
- Updated dependencies: @sheetwrite/core@0.8.1

## 0.8.0

### Minor Changes

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

### Patch Changes

- [#1721](https://github.com/chh-ay/sheetwrite/pull/1721) [`3af2411`](https://github.com/chh-ay/sheetwrite/commit/3af24113b24f45e4d28d3bcfcd7792083a877021) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: date arithmetic in the engine and the query steps names its rounding. No behaviour change.

- [#1740](https://github.com/chh-ay/sheetwrite/pull/1740) [`ae26679`](https://github.com/chh-ay/sheetwrite/commit/ae266796a85be45adf1ff91279170ae33623f8ae) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny functions with several flag arguments. No behaviour change.

- [#1711](https://github.com/chh-ay/sheetwrite/pull/1711) [`95226db`](https://github.com/chh-ay/sheetwrite/commit/95226db2ad8725427d2d83e23f6e4c22a15d7fdf) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny lossless casts written with `as`, struct literals out of field order, casts to the type a value already has, lifetimes named for one use, and unexplained enum size differences. No behaviour change.

- [#1706](https://github.com/chh-ay/sheetwrite/pull/1706) [`1ba989c`](https://github.com/chh-ay/sheetwrite/commit/1ba989c8a31aa382378ebd19a5903fa74e11bc06) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny functions with more than five arguments. No behaviour change.

- [#1572](https://github.com/chh-ay/sheetwrite/pull/1572) [`e80c7d7`](https://github.com/chh-ay/sheetwrite/commit/e80c7d7d5cb495dd973745f12b9cab7c93fabe06) Thanks [@chh-ay](https://github.com/chh-ay)! - Errors that Sheetwrite writes now carry a stable `messageId`, such as `"addon-listed-twice"`, that names the exact failure; `SheetwriteError.toJSON()` includes it. The new errors reference in the docs lists every id with its English text. `code` and the English `message` are unchanged.

- [#1739](https://github.com/chh-ay/sheetwrite/pull/1739) [`369e91e`](https://github.com/chh-ay/sheetwrite/commit/369e91e473b57681770609160ed9b91e98240de4) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the history and query crates name their bindings with words. No behaviour change.

- [#1751](https://github.com/chh-ay/sheetwrite/pull/1751) [`292f08b`](https://github.com/chh-ay/sheetwrite/commit/292f08b35cb8f2c2b0ab49438039a011811d9dee) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the history and query crates branch in the parent and compute in small leaves. No behaviour change.

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1516](https://github.com/chh-ay/sheetwrite/pull/1516) [`80a56f1`](https://github.com/chh-ay/sheetwrite/commit/80a56f1d541e14750551f5e15086760cea82aed2) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved query loads a date column in the short date of the target column's `numberLocale`, `m/d/yyyy` in US English and by default, as Excel loads a date in the locale's short date, instead of `yyyy-mm-dd`. `shortDateFormat(locale)` in `@sheetwrite/core` returns that format.

- [#1517](https://github.com/chh-ay/sheetwrite/pull/1517) [`861fb23`](https://github.com/chh-ay/sheetwrite/commit/861fb2340ce34711a9e2d06e980b230d1280e80e) Thanks [@chh-ay](https://github.com/chh-ay)! - The engines' Rust dependencies are updated. That includes `pin-project-lite` 0.2.19, which replaces the yanked 0.2.17 and fixes its soundness bugs. The engines' code is unchanged.

- [#1710](https://github.com/chh-ay/sheetwrite/pull/1710) [`37a45fe`](https://github.com/chh-ay/sheetwrite/commit/37a45fe6ab02a2320ed803a020c50262aebfe8af) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's lint exceptions are `expect` attributes, so each fails the build once its lint no longer fires. No behaviour change.
- Updated dependencies: @sheetwrite/core@0.8.0

## 0.7.4

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.4

## 0.7.3

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.3

## 0.7.2

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.2

## 0.7.1

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.1

## 0.7.0

### Minor Changes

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

- [#370](https://github.com/chh-ay/sheetwrite/pull/370) [`033843c`](https://github.com/chh-ay/sheetwrite/commit/033843c35626fbad5bc21a8a1173983ebcd585cc) Thanks [@chh-ay](https://github.com/chh-ay)! - Add the optional headless query engine. Rust parses host-owned CSV and JSON bytes
  and runs filter, select, rename, change type, sort-merge join, sorted grouping,
  and mixed-type unpivot steps over typed column arrays.
  
  The query artifact loads only on demand. Typed buffers preserve nulls and cell
  errors, fatal failures return structured diagnostics, and expanding operations
  check resource limits. The engine does not fetch data or store credentials. The
  default and full formula engine artifacts are unchanged.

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

- [#383](https://github.com/chh-ay/sheetwrite/pull/383) [`5e9ba79`](https://github.com/chh-ay/sheetwrite/commit/5e9ba79d2fc0eb562fde68a2261f3633d678bd3a) Thanks [@chh-ay](https://github.com/chh-ay)! - Save refreshable queries in the workbook. `workbook.queries` holds each query's
  source, steps and output table. The undoable, synced `setQuery` and `removeQuery`
  operations change them. `createQuerySession(grid, { fetchSource })` checks
  definitions in the query engine. It refreshes one query, or all queries, as one
  undoable transaction that writes the output tables. Sources load only through the
  host callback. CSV records with fewer fields than the declared columns have null
  in the missing columns, and extra fields are ignored, as in Power Query's
  `Csv.Document`.

### Patch Changes

- [#724](https://github.com/chh-ay/sheetwrite/pull/724) [`e4890e6`](https://github.com/chh-ay/sheetwrite/commit/e4890e6389937780f9a237cbbf3f9f6e6fcf59ed) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes the query limits and their defaults, diagnostics, mixed-column lanes, batches, inputs, `QueryError`, the session and fetch options, and what the loaders return.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - The query engine rejects output column names that differ only in letter case in any alphabet, such as `Ä` and `ä`, with `duplicate-column`, as Excel table headers must differ in more than case; before, only ASCII letter case was ignored and the refresh could not write the table.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import keeps a CSV query as text when the `Columns` option of `Csv.Document` gives a different column count than the query declares, instead of ignoring the option.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import keeps a join as text when the left table of the join is not the previous step, instead of joining the previous step.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query export refuses a query list whose code lanes are longer than a saved plan may be, as plan decoding already does, instead of reading it in full.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query export gives two queries whose names differ only in the case of non-ASCII letters, such as `Ä` and `ä`, different member names, as it already did for ASCII letters.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query export reports a CSV or JSON query whose locator is not an http(s) URL with the loss code `source-locator` instead of `host-source`, which now names only host-supplied sources.

- [#1268](https://github.com/chh-ay/sheetwrite/pull/1268) [`ab70b28`](https://github.com/chh-ay/sheetwrite/commit/ab70b2884b65dfb80dad32202e4db50f4dbb9fe7) Thanks [@chh-ay](https://github.com/chh-ay)! - The query engine drops a shape-limit check after each step that no step could fail; the steps that grow a table already check the limit themselves.

- [#1329](https://github.com/chh-ay/sheetwrite/pull/1329) [`a06f1c9`](https://github.com/chh-ay/sheetwrite/commit/a06f1c9318a843783a9c149c49b75ca070bb8a81) Thanks [@chh-ay](https://github.com/chh-ay)! - Query column names and query names now count as the same name when they differ only in Unicode form, such as "Ä" typed as one character or as "A" with a combining diaeresis, as table names and headers already do. A query whose output columns differ only that way is refused with `duplicate-column` when it is defined, instead of failing later when a refresh writes its table. Two saved queries named that way are refused as duplicates, and the Power Query export renames the second one.

- [#1052](https://github.com/chh-ay/sheetwrite/pull/1052) [`719ad6e`](https://github.com/chh-ay/sheetwrite/commit/719ad6ea2bcafe607cbae3046ec86e7b0cf830a2) Thanks [@chh-ay](https://github.com/chh-ay)! - Refreshing a saved query writes its table faster. A packed block interns each entry of its style table once, on first use, instead of once per cell, and the queries package lays out the output block without an object per cell. Cells, styles and style ids do not change.

- [#1243](https://github.com/chh-ay/sheetwrite/pull/1243) [`7c980ab`](https://github.com/chh-ay/sheetwrite/commit/7c980abd613c68eeebf0c0f1b9312f2a9ffd3f83) Thanks [@chh-ay](https://github.com/chh-ay)! - A disposed query session no longer changes the grid: `define` and `remove` throw a `SheetwriteError` with code `unavailable`, as refreshes already resolve `{ status: "aborted" }`. The session is disposed when its grid is destroyed or the queries add-on is removed.
- Updated dependencies: @sheetwrite/core@0.7.0
