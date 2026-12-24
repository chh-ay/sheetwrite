# @sheetwrite/core

The imperative Sheetwrite engine for vanilla applications and advanced framework consumers.

## Install

```sh
npm install @sheetwrite/core   # or: pnpm add, yarn add, bun add
```

`@sheetwrite/wasm` is a runtime dependency and does not need to be installed separately.

## Usage

```ts
import { createGrid, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [
    {
      id: "sheet1",
      name: "Products",
      rowCount: 2,
      columns: [
        { key: "name", header: "Name", width: 180 },
        { key: "price", header: "Price", width: 100 },
      ],
    },
  ],
};

const host = document.querySelector<HTMLElement>("#grid");
if (!host) throw new Error("The page has no #grid element.");

const grid = await createGrid(host, {
  workbook,
  data: {
    rowCount: 2,
    columns: { name: ["Notebook", "Pen"], price: [12.5, 2.25] },
  },
});
```

`createGrid` loads the engine by itself. On a page's first start, the values show before the promise resolves; keys and clicks wait and are then done in order. To show a saved document, pass `snapshot` in place of `workbook` and `data`.

The `engine` option sets how the engine loads: `addons` installs add-ons, `preload` names engine families to load first, and `source` gives the WASM file or its bytes for a bundler that does not find it. If the view can go away while the grid starts, pass an `AbortSignal` as `signal` and abort it then. The element is as before at once, and the promise rejects with the signal's reason.

Call `await initSheetwrite()` only to use the engine without a grid, for example for stores, CSV, XLSX or formulas. You can call it more than once: calls share one load, and a failed load can be tried again.

Framework users should normally install only `@sheetwrite/react`, `@sheetwrite/vue`, or `@sheetwrite/svelte` and import that package's `styles.css`; the adapters initialize WASM automatically.

`styles.css` holds every part of the stylesheet in one file, so a shadow root can also adopt it as a CSS module script. To ship less CSS, import only the parts your grid uses from `@sheetwrite/core/styles/` (`grid.css` first); see [Stylesheet parts](https://www.sheetwrite.dev/docs/features/formatting/styles/#stylesheet-parts).

## New in 0.7.0

Read the [0.7.0 upgrade guide](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/) before you upgrade. Add-ons install through `engine.addons` of `createGrid`, or `initSheetwrite({ addons })` without a grid; the `/register` imports and the positional `initSheetwrite(source, engine)` are removed.

- **Sort in place.** `grid.sortBy`, `grid.sortRange` and `store.sortRange` move the cells in Excel's sort order, as one undoable, synced change. The display-only sort is now `grid.setViewSort`. See [Sort cells in place](https://www.sheetwrite.dev/docs/features/data/data-operations/#sort-cells-in-place).
- **Data model and dashboards.** Tables relate one-to-many, pivots use fields from related tables, and measures calculate in each pivot cell's filter context. Dashboard sheets hold pivots, slicers, PivotCharts and KPI cards. See [Data model](https://www.sheetwrite.dev/docs/features/analysis/data-model/) and [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/).
- **Version history.** `historyAddon()` from `@sheetwrite/core/history` adds Review › Version History. `HistoryArchive` saves, compares and restores versions; it replaces `RevisionCoordinator`. See [Version archives](https://www.sheetwrite.dev/docs/features/data/persistence/#opt-in-version-archives).
- **Linked workbooks and custom functions.** Formulas read other workbooks, such as `[Budget.xlsx]Annual!C10`. `externalLinksAddon({ resolve })` from `@sheetwrite/core/external-links` updates the links. `functionsAddon([...])` from `@sheetwrite/core/functions` installs JavaScript functions. Defined-name formulas and a Name Manager are new too. See [References and named ranges](https://www.sheetwrite.dev/docs/features/formulas/authoring-and-references/#references-ranges-and-named-ranges) and [Custom functions](https://www.sheetwrite.dev/docs/features/formulas/custom-functions/).
- **Excel editing.** AutoFilter, cut and paste that moves cells, Paste Special, Data Validation, Format Cells, Excel's keys with a Keyboard shortcuts panel (`config.keyboardSettings: true`), AutoComplete, formula help and a compact ribbon (`config.ribbon: { mode: "compact" }`). New sheets and columns without a `type` use the `general` column type. See [AutoFilter](https://www.sheetwrite.dev/docs/features/data/autofilter/), [Keyboard shortcuts](https://www.sheetwrite.dev/docs/features/grid/keyboard-shortcuts/) and [Formula help](https://www.sheetwrite.dev/docs/features/formulas/formula-help/).
- **Grid.** `grid.importWorkbook` replaces the document without recreating the grid. `grid.trimMemory()` gives back memory the grid can build again.

## New in 0.6.0

- **Ribbon.** Set `config.ribbon: true`, or `ribbon: true` in the shell, to get an Excel-style ribbon with Home, Insert, Data and View tabs. Groups shrink, then fold into dropdowns, as the grid narrows. The ribbon loads as its own chunk, so grids without a ribbon do not download it. New `GridActions` include `setBorders`, `setFontFamily`, `setNumberFormat`, `mergeAndCenter`, `autoSum` and `freezePanes`. See [Toolbar and ribbon](https://www.sheetwrite.dev/docs/features/grid/toolbar-and-ribbon/).
- **Status bar.** `grid.summarizeSelection(signal?)` returns Count, Sum, Average, Min and Max for the selected cells that the user can see. It reads in bounded chunks between frames, and an `AbortSignal` cancels it. The shell status line shows Average, Count and Sum. The shell name box also accepts ranges such as `B2:D9`. See [Status bar](https://www.sheetwrite.dev/docs/features/grid/status-bar/).
- **Formulas.** Both engines add volatile recalculation, `RAND`, `RANDBETWEEN`, `FORMULATEXT`, `ISFORMULA`, `HYPERLINK`, `CELL`, `OFFSET`, `INDIRECT` and `AREAS`, plus intersection, union and 3-D references. The undoable `setCalculation` document operation sets `{ iterate, maxIterations, maxChange }`; snapshots store it as `workbook.calculation`. See [Volatile functions](https://www.sheetwrite.dev/docs/features/formulas/volatile-functions/), [Operators](https://www.sheetwrite.dev/docs/features/formulas/operators/) and [Iterative calculation](https://www.sheetwrite.dev/docs/features/formulas/iterative-calculation/).
- **Streaming export.** CSV, TSV and XLSX files can be written as a `ReadableStream<Uint8Array>`. The XLSX streams need `@sheetwrite/xlsx`. See [Large files and streaming](https://www.sheetwrite.dev/docs/import-export/large-files-and-streaming/).
- **Undo and sync.** Large undo restores packed engine snapshots without expanding them into JavaScript arrays. History keeps at most 200 entries and 256 MiB of reported range-snapshot bytes; the newest entry always stays undoable. This is not a total memory cap. A `SyncCoordinator` commit no longer scans the pending queue. See [Editing and clipboard](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/) and [Collaboration](https://www.sheetwrite.dev/docs/features/collaboration/).

## Engine families

The engine, `@sheetwrite/wasm`, computes every function, LAMBDA, GROUPBY and PIVOTBY, pivot table and data model. The first download holds the common functions; families such as statistics, finance and pivot tables load the first time a formula needs them. Until its family arrives, the formula shows `#GETTING_DATA`. To load families before the grid shows, name them, or `"all"`, when you start it:

```ts
import { createGrid, loadEngineFamilies } from "@sheetwrite/core";

const grid = await createGrid(host, {
  workbook,
  data,
  engine: { preload: ["stats", "finance"] },
});
// Later, before an export that runs every formula:
await loadEngineFamilies(["dates", "text"]);
```

See [Engine families](https://www.sheetwrite.dev/docs/start/engine-families/) and the [function reference](https://www.sheetwrite.dev/docs/reference/formula-functions/).

## Optional XLSX support

Core includes CSV/TSV and the backend-neutral canonical XLSX contracts, but no
Excel library or concrete XLSX implementation. Install and register the
optional package before `grid.exportXlsx()`, a framework toolbar XLSX action,
or any table/workbook XLSX function:

```sh
npm install @sheetwrite/xlsx
```

```ts
import {
  fromXlsxTable,
  fromXlsxWorkbook,
  initSheetwrite,
  toXlsxTable,
  toXlsxWorkbook,
} from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });
```

A page with a grid passes the add-on to `createGrid` instead: `engine: { addons: [xlsxAddon()] }`.

The table APIs exchange the first sheet with a synthesized header row. The
workbook APIs preserve multi-sheet `WorkbookSnapshot` semantics and use an
in-memory backend with a default 1,000,000-populated-cell limit. Without
the add-on, each core XLSX function throws an error telling the caller to
install `@sheetwrite/xlsx` and call `initSheetwrite({ addons: [xlsxAddon()] })`.

Workbook import and export also keep unmodeled XLSX parts within resource limits.
Cell edits drop kept charts and pivot tables with a warning. Structural edits
drop affected images. Streamed XLSX output and `Blob` workbook input are available.
See [Kept parts and round trips](https://www.sheetwrite.dev/docs/import-export/kept-parts-and-round-trips/)
and [Large files and streaming](https://www.sheetwrite.dev/docs/import-export/large-files-and-streaming/).
