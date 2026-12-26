# @sheetwrite/vue

## 0.9.0

### Minor Changes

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

### Patch Changes

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - The date picker can show week numbers: `datePicker: { weekNumbers: "iso" }`, or `"locale"` for the way the column's locale counts. They are off by default.
  
  The framework components compare the settings of `datePicker` and `rowSelection` by their fields. Settings written inline, such as `rowSelection={{ selectAll: "all" }}`, made a new grid on every render before.

- [#2316](https://github.com/chh-ay/sheetwrite/pull/2316) [`c1e1942`](https://github.com/chh-ay/sheetwrite/commit/c1e194272811c94ebf26b1a3f62a5dee5fc10ee9) Thanks [@chh-ay](https://github.com/chh-ay)! - Editors explain `Column`, `Sheet`, `ProtectedRange` and the `data` option in plainer words: what a column's `key` and `header` do, that the first column is `col` 0, and that locked ranges hold in the browser only.
- Updated dependencies: @sheetwrite/core@0.9.0

## 0.8.1

### Patch Changes

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.
- Updated dependencies: @sheetwrite/core@0.8.1

## 0.8.0

### Minor Changes

- [#1911](https://github.com/chh-ay/sheetwrite/pull/1911) [`776e954`](https://github.com/chh-ay/sheetwrite/commit/776e954bea2f7f6611ddb106f5468a45f2d2fc9f) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell formatted as a date, a date and time or a time gets a picker under its editor. It opens on F2, a double-click or a tap. Typing in a cell keeps it closed until Alt+Down, and typed entry works as before. Alt+Down moves into the calendar: the arrow keys move a day or a week, Page Up and Page Down a month (with Shift, a year), Home and End go to the week's ends, Enter commits and Escape cancels. A format with a time adds hour, minute and, when the format shows them, second fields, plus AM/PM for a 12-hour format. The picker writes the text Excel's formula bar shows, so the entry passes the same checks as typed text. It reads Excel's 1900 date serials, the fictional 29 February 1900 included. Month and weekday names and the first day of the week follow the column's `numberLocale`. On a touch screen the days are 44 px targets and the keyboard stays down until Type. Where the grid is too small for the popover, the picker opens as a bottom sheet across the screen. The new `datePicker` grid option, which the React, Vue and Svelte grids also take, turns the picker off (`false`) or replaces it with a `CellEditor`.
  
  The cell editor grows over the cells beside it while its text is wider than its cell, as Excel's does: to the left for right-aligned text and both ways for centred text, up to the grid's edge. Text in a cell at the right edge of a phone's screen shows whole.

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

- [#1922](https://github.com/chh-ay/sheetwrite/pull/1922) [`5a2c482`](https://github.com/chh-ay/sheetwrite/commit/5a2c4824fd6bb1b5e8bcbcdbf18cbe32c5100868) Thanks [@chh-ay](https://github.com/chh-ay)! - An optional checkbox column for picking rows. `rowSelection: true` puts a checkbox before each row number and a select-all box in the corner, whose menu offers Select visible rows, Select all rows and Clear selection. Checks stay on their sheet rows through sorts, filters, hidden rows and row inserts or deletes; read and set them with `getSelectedRows`, `setSelectedRows`, `selectAllRows` and `clearRowSelection`, and follow them with the `row-selection-change` event (`onRowSelectionChange` in the adapters). The checkboxes work from the keyboard and with a screen reader, and the whole row header is the target on a touch screen.

- [#1700](https://github.com/chh-ay/sheetwrite/pull/1700) [`294cb72`](https://github.com/chh-ay/sheetwrite/commit/294cb723d2ef3c4f3b53618bfe3363f4a5a61f61) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting and AutoFill take Excel's custom lists. The Sort dialog's Order list ends in Custom List…, which opens Excel's Custom Lists dialog with the built-in day and month lists and the user's own: text in the chosen list sorts in its order before every other value, or after them in reverse. A sort key's new `customList` does the same in code and exports to XLSX. `config.customLists` holds the user's lists, which AutoFill continues too, and the `custom-lists-change` event (`onCustomListsChange` in the adapters) reports the lists the user adds, edits or deletes. AutoFill also takes the letter case of a list entry from its first two letters, as Excel does: `mOn` fills `tue`, `MOn` fills `TUE`.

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

### Patch Changes

- [#1882](https://github.com/chh-ay/sheetwrite/pull/1882) [`428cb80`](https://github.com/chh-ay/sheetwrite/commit/428cb80fb65e6cd573238c6414f6a6360073e4ad) Thanks [@chh-ay](https://github.com/chh-ay)! - `@sheetwrite/core/adapter` exports the list of adapter events, `GRID_ADAPTER_EVENTS`, which maps each handler prop, such as `onGridChange`, to the event name the Vue adapter emits, such as `grid-change`. It also exports `forwardAdapterEvents`, which calls a host's current handlers when the grid fires their events, and `withoutAdapterEventHandlers`, which leaves the handler props out of the attributes put on the host. The React, Vue and Svelte adapters use them, so an event added to the grid reaches all three. Their props and events don't change.

- [#1941](https://github.com/chh-ay/sheetwrite/pull/1941) [`c74e817`](https://github.com/chh-ay/sheetwrite/commit/c74e817f60a95fa0bcc5787956cae751e8a6ff77) Thanks [@chh-ay](https://github.com/chh-ay)! - `grid.notify({ message, kind, action, duration })` shows a notice over the grid's cells: info, success, warning or error, with an optional button such as Undo. Notices never take the focus, stay clear of the active cell, clear themselves after their duration (which stops while the pointer is over them or the focus is in them), stack up to three, and are read once by screen readers, a warning or an error at once. In the spreadsheet shell, F6 reaches them and Escape dismisses one.
  
  `grid.progress({ message, value, count, cancel })` shows long work after a short delay, in the shell's status bar as Excel shows Calculating, and returns `update()` and `done(outcome?)`. Screen readers hear it once when it shows and once when it ends. The grid option `progress: "statusBar" | "prominent"` chooses where it shows.
  
  The grid's own messages are notices: a refused paste, cells a validation rule refused, rows a filter hid during a cut or paste, a failed command, and a failed export, which now offers Try again. XLSX import and export and Refresh All show their progress, and so do async custom functions: `Waiting on 3 results`, with Cancel aborting the calls.

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1518](https://github.com/chh-ay/sheetwrite/pull/1518) [`6f4918c`](https://github.com/chh-ay/sheetwrite/commit/6f4918c2ec185a6016cc35ad020ac28f9100bbb9) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Excel's PivotTable Analyze and Design tabs, which show while the active cell is in a pivot. Analyze has PivotTable Name and Options, Field Settings, Refresh and Refresh All, Change Data Source, Clear All and Clear Filters, Select (Labels and Values, Values, Labels, Entire PivotTable), Move PivotTable, PivotChart, Recommended PivotTables and Field List. Design has Subtotals, Grand Totals, Report Layout (compact and tabular form), the PivotTable Style Options and the PivotTable Styles gallery. Add Excel's Value Field Settings (Custom Name, which refuses a source field's name as Excel does, Summarize Values By and Number Format through Format Cells), PivotTable Options, Change PivotTable Data Source, Move PivotTable and Recommended PivotTables (also on Insert › Tables). Data › Refresh All also refreshes pivots. New `PivotDefinition` options `autofitColumns` (Excel's "Autofit column widths on update", on by default) and `preserveFormatting` ("Preserve cell formatting on update"), kept in XLSX as `useAutoFormatting` and `preserveFormatting`. The Recommended PivotTables preview is styled by the new stylesheet part `styles/pivot-dialogs.css`.
- Updated dependencies: @sheetwrite/core@0.8.0

## 0.7.4

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.4

## 0.7.3

### Patch Changes

- [#1401](https://github.com/chh-ay/sheetwrite/pull/1401) [`3d2c3e1`](https://github.com/chh-ay/sheetwrite/commit/3d2c3e19b8e70347706089a7487dc1829198247d) Thanks [@chh-ay](https://github.com/chh-ay)! - Doc comments now call Keyboard shortcuts a dialog, list every ribbon tab, describe `ValidationPolicy`, `ChartRange`, `ChartSeries`, `ChartView` and `Theme.accent` in plain words, and add the stylesheet import to the React examples.
- Updated dependencies: @sheetwrite/core@0.7.3

## 0.7.2

### Patch Changes

- [#1388](https://github.com/chh-ay/sheetwrite/pull/1388) [`a15f59c`](https://github.com/chh-ay/sheetwrite/commit/a15f59c52701816fe6bf77764d08c53b2b484421) Thanks [@chh-ay](https://github.com/chh-ay)! - Report loading changes and show placeholders in dense mode. The new `loading-change` grid event, `{ sheet, waiting }`, fires when the rows the grid shows start or stop waiting on `getRows`; React forwards it as `onLoadingChange`, Vue as `@loading-change` and Svelte as `onLoadingChange`. In dense datasource storage, an empty cell whose rows have not arrived now paints the same static loading bar as paged storage and reads as "Loading" to screen readers; `getCell`, copy and export still return it as empty.

- [#1392](https://github.com/chh-ay/sheetwrite/pull/1392) [`6853a49`](https://github.com/chh-ay/sheetwrite/commit/6853a49213584cf2171deb36ee98db43123365c1) Thanks [@chh-ay](https://github.com/chh-ay)! - Cover slow devices from the first byte to the first frame. The adapters' `fallback` now stays over the host until the grid's first frame is painted, including a worker renderer's first frame, and then fades out (at once under `prefers-reduced-motion`), so a slow device never shows an empty box between the engine loading and the grid painting. Without a `fallback`, the adapters show a built-in skeleton: static DOM and CSS with the column header bar, the row header strip, faint grid lines at the grid's own sizes, and the toolbar and sheet tab bands when they are on; `skeleton={false}` turns it off. A vanilla page calls `renderGridSkeleton(host, options)` before `initSheetwrite`, and `createGrid` removes the skeleton after its first frame. An opt-in shimmer is CSS only (`--sheetwrite-skeleton-shimmer: sheetwrite-shimmer`). A chart shows a static chart shape until the charts chunk draws it, a lazily loaded panel shows a skeleton body until its code arrives, and opening a large workbook shows a quiet "Opening workbook…" status while the host is `aria-busy`.

- [#1384](https://github.com/chh-ay/sheetwrite/pull/1384) [`e7fb5ff`](https://github.com/chh-ay/sheetwrite/commit/e7fb5ff6985cf0c3a934d859ddbaa94a7d1a70b0) Thanks [@chh-ay](https://github.com/chh-ay)! - Show loading states without animating the canvas. A cell whose page has not loaded in paged datasource storage, and a formula that reads one, now paints a static bar in the new `--sheetwrite-skeleton` colour (the text colour at 12 % over the cell) instead of the `#LOADING!` text; `getCell`, copy and export still return `#LOADING!`. The grid's `role="grid"` element carries `aria-busy="true"` while the rows it shows wait on `getRows`, and reads a loading cell as "Loading". The React, Vue and Svelte hosts carry `aria-busy="true"` while the WASM runtime initializes.
- Updated dependencies: @sheetwrite/core@0.7.2

## 0.7.1

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.1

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

- [#543](https://github.com/chh-ay/sheetwrite/pull/543) [`9a85f26`](https://github.com/chh-ay/sheetwrite/commit/9a85f26aecb57b42ff10f8f4702d2f833c5ea259) Thanks [@chh-ay](https://github.com/chh-ay)! - The stylesheet ships in parts under `@sheetwrite/core/styles/`: `grid.css` (always needed), `formula-help.css`, `find.css`, `ribbon.css`, `panels.css`, `context-menu.css`, `tabs.css`, `charts.css`, `icons.css` and `dashboard.css`. A grid with only `grid.css` ships about 5 KB of CSS instead of 89.5 KB. `styles.css` imports every part, so an app that imports it looks the same as before. The framework adapters have the same parts, for example `@sheetwrite/react/styles/ribbon.css`. In a development build, a widget whose part is missing logs one warning that names the part.
  
  The command icon sheet is now its own file, `styles/icons.svg`, which `icons.css` loads, instead of a `data:` URL inside the stylesheet. Only pages that show icons download it, and the browser caches it. `@sheetwrite/core/icons.svg` still points at the same sheet.
  
  Upgrade checklist:
  
  - Nothing to do if you import `styles.css` with Vite, webpack or Next.js: they copy `icons.svg` into the build.
  - With esbuild, give `.svg` files a loader, for example `loader: { ".svg": "file" }`. Without one, the build fails with `No loader is configured for ".svg" files: icons.svg`.
  - If you set `--sheetwrite-icon-sheet` only because your Content Security Policy blocks `data:` images, you can remove it: the default sheet is now a file from your own origin.
  - To ship less CSS, replace `styles.css` with the parts your grid uses, `grid.css` first. The docs page on styles lists which part each widget needs.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Users can change the grid's keys in a Keyboard shortcuts panel ([#802](https://github.com/chh-ay/sheetwrite/issues/802)). Excel's keys stay the defaults.
  
  - `config.keyboardSettings: true` turns the panel on. It opens from File › Options › Keyboard Shortcuts in the ribbon, from a gear in the compact ribbon, and from `grid.openKeyboardSettings()`. Its code loads on first use.
  - The user searches commands by name or keys, or presses keys to find the command that owns them. Each row shows the keys beside Excel's default.
  - The user records new keys, swaps or replaces keys another command owns, and resets one command or all of them. Undo reverts the last change, and Export and Import move the bindings as JSON. Each change applies at once.
  - Keys that type, move in the sheet, or never reach the page are refused with the reason. Examples: Ctrl+W in Chrome, and ⌘⇧3 on a Mac.
  - The grid emits `key-bindings-change` with the bindings that differ from Excel's. The host stores them and passes them back through `config.keyboard.bindings`. The adapters forward the event as `onKeyBindingsChange` in React and Svelte, and as `@key-bindings-change` in Vue.
  - `keyboardSettings: { locked: [...] }` shows commands read-only. New types: `KeyBindings` and `KeyboardSettingsOptions`.

### Patch Changes

- [#1340](https://github.com/chh-ay/sheetwrite/pull/1340) [`ea391f5`](https://github.com/chh-ay/sheetwrite/commit/ea391f5e510e9fbfc6dde9369b2f076d62da215d) Thanks [@chh-ay](https://github.com/chh-ay)! - A React or Vue grid mounted on a page whose WASM is already initialized no longer renders its fallback before the grid appears, as the Svelte grid already did. Both rendered the fallback first and removed it once the grid was created. During server rendering and hydration the fallback still shows, because the server has no WASM.

- [#320](https://github.com/chh-ay/sheetwrite/pull/320) [`5409cb5`](https://github.com/chh-ay/sheetwrite/commit/5409cb525b6a0946f890b2c4cf3b897512b3ce9f) Thanks [@chh-ay](https://github.com/chh-ay)! - Unmounting a React, Vue or Svelte grid destroys it and aborts its pending summaries, lazy chrome, clipboard work and built-in saves without an error event. Late initialization and publication failures from an unmounted or replaced grid are not reported. Shared WASM initialization continues for other mounted grids.
  
  **Upgrade checklist:** treat an `AbortError` from `grid.summarizeSelection()` after unmount as cancellation. Destroy host-created sync and collaboration coordinators yourself when the view is removed.

- [#320](https://github.com/chh-ay/sheetwrite/pull/320) [`5409cb5`](https://github.com/chh-ay/sheetwrite/commit/5409cb525b6a0946f890b2c4cf3b897512b3ce9f) Thanks [@chh-ay](https://github.com/chh-ay)! - `<Sheetwrite>` reports an invalid `height`/`fill` combination as `SheetwriteError` with code `invalid-argument` and operation `create-grid`.
  
  **Upgrade checklist:** code that caught this as a plain `Error` by message should check `error.code === "invalid-argument"`.
- Updated dependencies: @sheetwrite/core@0.7.0

## 0.6.1

### Patch Changes

- Updated dependencies [[`c29a25a`](https://github.com/chh-ay/sheetwrite/commit/c29a25a65c4ff01ae32ad89fc6b32dde4798ffde)]:
  - @sheetwrite/core@0.6.1

## 0.6.0

### Minor Changes

- fbdd6db: Release with the other packages, so all eight packages share version 0.6.0 and the adapters depend on `@sheetwrite/core` 0.6.0. The adapter APIs do not change.

### Patch Changes

- 8d70aae: Package READMEs and API doc comments link to the restructured documentation pages.
- 3bdb073: The packages are smaller to install. The code is not minified and stays readable.
  
  - `@sheetwrite/core` is 1.83 MB → 1.55 MB unpacked (387 KB → 350 KB packed), with 214 → 157 files.
  - The packages publish only the type declarations that their entry points use. Core no longer ships 57 internal declaration files (117 KB), and `@sheetwrite/xlsx` no longer ships 8. You cannot import these files through the package `exports`, so no types change.
  - The published JavaScript uses 2-space indentation instead of 4. This saves 155 KB in core and 20 KB in `@sheetwrite/xlsx`.
  - `@sheetwrite/wasm` and `@sheetwrite/formulas` no longer publish `pkg/sheetwrite_wasm_bg.wasm.d.ts` (14 KB each). No entry point refers to it, and `sheetwrite_wasm.d.ts` has the same types.
- Updated dependencies [cbcf0b8]
- Updated dependencies [81e45e3]
- Updated dependencies [92dcd37]
- Updated dependencies [d99f762]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [92dcd37]
- Updated dependencies [92dcd37]
- Updated dependencies [b6f333c]
- Updated dependencies [8d70aae]
- Updated dependencies [9dc3ab1]
- Updated dependencies [03ad409]
- Updated dependencies [286ac93]
- Updated dependencies [ec8e0ee]
- Updated dependencies [0b5cc2d]
- Updated dependencies [ec8e0ee]
- Updated dependencies [78665d3]
- Updated dependencies [60590f9]
- Updated dependencies [c56a350]
- Updated dependencies [c0f9c00]
- Updated dependencies [0f36fda]
- Updated dependencies [92dcd37]
- Updated dependencies [c56a350]
- Updated dependencies [3bdb073]
- Updated dependencies [ec8e0ee]
- Updated dependencies [bcfe991]
- Updated dependencies [bcfe991]
- Updated dependencies [2984b0b]
- Updated dependencies [5308206]
  - @sheetwrite/core@0.6.0

## 0.5.4

### Patch Changes

- cb8a609: Remove `sourceMappingURL` comments that pointed to source map files the packages do not publish. Debuggers and bundlers no longer try to load missing maps.
- Updated dependencies [cb8a609]
  - @sheetwrite/core@0.5.4

## 0.5.3

### Patch Changes

- 885b764: Package READMEs show npm, pnpm, Yarn, and Bun install commands, and the core and WASM READMEs explain how to select the full formula engine.
- 222a3f8: Publish readable JavaScript again. 0.5.2 removed whitespace from the published files, so stack traces pointed into one long line and the code in `node_modules` was hard to read and debug. Your bundler still minifies your app build. Module paths, exports, and type documentation do not change.
- Updated dependencies [885b764]
- Updated dependencies [222a3f8]
  - @sheetwrite/core@0.5.3

## 0.5.2

### Patch Changes

- 2e4231c: Remove comments and extra whitespace from published JavaScript to reduce package download and installed sizes. Keep module paths, exported names, type documentation, and WebAssembly binaries unchanged.
- Updated dependencies [e09f014]
- Updated dependencies [f836aba]
- Updated dependencies [2e4231c]
  - @sheetwrite/core@0.5.2

## 0.5.1

### Patch Changes

- 7d9b52a: Add checked API examples and links for grid setup, data, synchronization, framework components, engine selection, and XLSX import and export.
- Updated dependencies [1f50d09]
- Updated dependencies [7d9b52a]
- Updated dependencies [edb091d]
  - @sheetwrite/core@0.5.1

## 0.5.0

### Minor Changes

- 4e5b8e2: Align the framework adapters and XLSX integration with the coordinated Sheetwrite 0.5.0 release.
- e6b6dbb: Share adapter initialization, reset classification, Grid generation publication, and retirement through `createAdapterGridController` in `@sheetwrite/core/adapter`. Apply pending live options before readiness, retire a new Grid when publication or readiness callbacks throw, preserve first-source loader diagnostics without replacing healthy Grids, and treat omitted and canvas renderers as the same input.

### Patch Changes

- ed66b6d: Faster large edits, scrolling and collaboration paths. Results are unchanged; numbers are medians from alternating runs.
  
  - A large `setBlock` measures its payload once per commit instead of three times: a 1,000,000-cell block write is 60% faster (1,364 ms to 545 ms), 50% faster with detailed change capture.
  - Number and date cells reuse their formatted text, and wrapped text stops laying out lines that cannot be drawn: wrapped-text scrolling is 39% faster and number-format scrolling 14% faster.
  - Inserting rows with a row bridge checks duplicate IDs with a set: inserting 10,000 rows into 1,000,000 fell from 34.7 s to 5 ms.
  - Framework adapters subscribe to command state only while a command-state handler exists, so selection skips the per-cell summary otherwise (24% faster selection without a handler).
  - Rebasing operations no longer clones them a second time (98% faster for a large block), and sparse writes skip validation rules outside the written area (22% faster with 100 unrelated rules).
  - A search highlight or note on a partly visible top row is no longer dropped, and a command-state handler installed inside a selection or change callback now receives the following emission.
- cb78a4b: Exclude source maps from published library packages to reduce download and install size. Keep maps in local builds for development and size analysis.
  
  Declare only CSS files as side effects in the React, Vue, and Svelte adapters. Bundlers can remove unused JavaScript and keep imported stylesheets.
- Updated dependencies [a490186]
- Updated dependencies [b2379eb]
- Updated dependencies [fca4622]
- Updated dependencies [be6b618]
- Updated dependencies [ed66b6d]
- Updated dependencies [a9a3c5f]
- Updated dependencies [9915236]
- Updated dependencies [11e9336]
- Updated dependencies [b8dbb50]
- Updated dependencies [a767c8b]
- Updated dependencies [26a3552]
- Updated dependencies [0f4b9da]
- Updated dependencies [d1d34b9]
- Updated dependencies [cf1a10c]
- Updated dependencies [48be92d]
- Updated dependencies [ef2b0f5]
- Updated dependencies [2c03528]
- Updated dependencies [2b5f1eb]
- Updated dependencies [cb12daa]
- Updated dependencies [73cb52a]
- Updated dependencies [4d4b204]
- Updated dependencies [be093cd]
- Updated dependencies [43b0e9c]
- Updated dependencies [7221484]
- Updated dependencies [b54b29a]
- Updated dependencies [e6b6dbb]
- Updated dependencies [e725d98]
- Updated dependencies [eb1c786]
- Updated dependencies [bc7bc53]
- Updated dependencies [59e8d1a]
- Updated dependencies [fdc14ce]
- Updated dependencies [99435f8]
  - @sheetwrite/core@0.5.0

## 0.4.0

### Minor Changes

- Align the framework adapters and XLSX integration with the coordinated Sheetwrite 0.4.0 release.

### Patch Changes

- Updated dependencies [8457eca]
- Updated dependencies [dac694a]
- Updated dependencies [0e09ecc]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [55b1f35]
- Updated dependencies [b225783]
- Updated dependencies [41f6749]
- Updated dependencies [ce1e404]
  - @sheetwrite/core@0.4.0

## 0.3.1

### Patch Changes

- Correct the Vue adapter release metadata and package-specific changelog without changing runtime behavior.
- Updated dependencies
  - @sheetwrite/core@0.3.1

## 0.3.0

### Minor Changes

- e551eb0: Emit typed `SheetwriteError` failures through the `initialization-error` event while preserving Vue grid readiness and input-reset lifecycle behavior.

### Patch Changes

- Updated dependencies [e551eb0]
  - @sheetwrite/core@0.3.0

## 0.2.0

### Minor Changes

- 6ed7572: Harden collaboration, persistence, paged datasource, snapshot, and spreadsheet interchange boundaries; add bounded XLSX import/export with independent producer coverage; improve large-dataset cache behavior and browser rendering; and ship complete framework, database, collaboration, interoperability, and performance showcases.
- 87fadb7: Strengthen collaboration recovery, bounded persistence and paging, snapshot resource enforcement, and framework adapter contracts.

  Replace the optional XLSX implementation with a bounded OOXML codec, broaden workbook fidelity and producer conformance, and add deterministic performance evidence.

  Ship searchable capability-owned evaluation surfaces for framework integration, database lifecycle, collaboration, interoperability, and million-row performance.

### Patch Changes

- Updated dependencies [6ed7572]
- Updated dependencies [87fadb7]
  - @sheetwrite/core@0.2.0
