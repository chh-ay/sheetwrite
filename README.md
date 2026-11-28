# Sheetwrite

A canvas spreadsheet and data grid backed by a Rust/WASM columnar engine, with an imperative core and React, Vue, and Svelte adapters.

[Documentation](https://www.sheetwrite.dev/docs/) ·
[Live showcases](https://www.sheetwrite.dev/showcases/) ·
[Release notes](https://www.sheetwrite.dev/docs/releases/) ·
[npm](https://www.npmjs.com/package/@sheetwrite/core)

## Use a framework adapter

Install one adapter. The core and the WASM engine install with it.

```sh
npm install @sheetwrite/react   # or: pnpm add, yarn add, bun add
```

```tsx
import { Sheetwrite } from "@sheetwrite/react";
import "@sheetwrite/react/styles.css";

<Sheetwrite
  columns={[
    { key: "name", title: "Name" },
    { key: "price", title: "Price", type: "currency" },
  ]}
  defaultRows={products}
  height={500}
  onGridChange={(event) => console.log(event.source, event.transaction.patches)}
/>;
```

Use the equivalent `Sheetwrite` export and package-local `styles.css` from `@sheetwrite/vue` or `@sheetwrite/svelte`. Framework components initialize WASM automatically on client mount.

`defaultRows` is an uncontrolled seed. Sheetwrite never mutates it; edits live in the grid. Changing its identity deliberately replaces the grid and creates a new readiness generation. Use `height` for fixed sizing or `fill` inside an ancestor that already has available height.

`onGridChange` is an observation hook, not an acknowledgement protocol. For
durable/versioned writes use `SyncCoordinator`; do not persist only
`event.changes`, which omits non-cell document operations.

`SheetwriteGrid` remains the advanced component for explicit `workbook` plus `data`/`datasource`. Reset-bound inputs are `workbook`, `data`, `datasource`, `datasourceStorage`, `renderer`, `workerUrl`, and `renderers`. Live inputs are `theme`, `readOnly`, `config`, `overscan`, and `minColumns`.

Readiness reports `{ grid, generation, reason }`, where reason is `initial`, `input-reset`, or `renderer-reset`. Grid events use collision-free names: `onGridChange`/`grid-change`, `onViewportChange`/`viewport-change`, selection, edit, search, and active-sheet variants. Native host change and scroll events remain available.

## Use the core without a framework

```sh
npm install @sheetwrite/core
```

```ts
import { createGrid, initSheetwrite, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

await initSheetwrite();

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [
    {
      id: "sheet1",
      name: "Products",
      rowCount: 2,
      columns: [
        { key: "name", header: "Name", width: 180, type: "text" },
        { key: "price", header: "Price", width: 100, type: "currency" },
      ],
    },
  ],
};

const grid = createGrid(document.querySelector("#grid")!, {
  workbook,
  data: {
    rowCount: 2,
    columns: { name: ["Notebook", "Pen"], price: [12.5, 2.25] },
  },
});
```

Call `initSheetwrite()` with no arguments; you can call it more than once. To load the WASM file yourself, for example with a bundler that cannot resolve it, see [Installation](https://www.sheetwrite.dev/docs/start/installation/).

## Choose a formula engine

The default engine, `@sheetwrite/wasm`, installs with the core. It has the standard functions and the smaller download. Install the full engine when the app needs analysis functions such as `GROUPBY`, `PIVOTBY`, `LAMBDA`, statistics, regression, and finance:

```sh
npm install @sheetwrite/formulas
```

```ts
import { initSheetwrite } from "@sheetwrite/core";
import * as formulas from "@sheetwrite/formulas";

await initSheetwrite({ engine: formulas });
```

Both engines have the same API. Select one before you create a Grid or a store. See [Choose an engine](https://www.sheetwrite.dev/docs/start/choose-an-engine/), [Analysis formulas](https://www.sheetwrite.dev/docs/features/formulas/analysis-formulas/) and the [function reference](https://www.sheetwrite.dev/docs/reference/formula-functions/).

## Add optional add-ons

Charts, XLSX, saved queries and formula assist are optional packages. Core does
not depend on them. Install the packages the app uses:

```sh
npm install @sheetwrite/charts @sheetwrite/xlsx @sheetwrite/queries @sheetwrite/formula-assist
```

Then install their add-ons, and the engine if you chose one, in one
`initSheetwrite` call before you create a Grid:

```ts
import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";
import { formulaAssistAddon } from "@sheetwrite/formula-assist";
import * as formulas from "@sheetwrite/formulas";
import { queriesAddon } from "@sheetwrite/queries";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({
  engine: formulas,
  addons: [chartsAddon(), xlsxAddon(), queriesAddon({ fetchSource }), formulaAssistAddon()],
});
```

`fetchSource` is your callback that returns the data for a saved query. It
applies your own credentials and network policy. See
[Charts](https://www.sheetwrite.dev/docs/features/analysis/charts/),
[Saved queries and refresh](https://www.sheetwrite.dev/docs/features/data/data-operations/#saved-queries-and-refresh)
and [Formula assist](https://www.sheetwrite.dev/docs/features/formulas/formula-assist/).

### XLSX

The XLSX functions are core exports. They work once the XLSX add-on is installed:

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

`grid.exportXlsx()` and framework toolbar XLSX actions use the table backend and
therefore require the XLSX add-on. `toXlsxTable` / `fromXlsxTable` provide
first-row-header, first-sheet interchange; `toXlsxWorkbook` /
`fromXlsxWorkbook` preserve multi-sheet snapshots, formula source, native
workbook tables and structured references, safe HTTPS/mailto or internal
hyperlinks, and the declared bounded conditional-format subset. Unsupported
OOXML table/format extensions emit structured warnings instead of silently
flattening into supported behavior. Calling any XLSX function without the
add-on throws an error naming the missing package. CSV and TSV need no add-on.
See [XLSX export](https://www.sheetwrite.dev/docs/import-export/xlsx-export/)
and the [detailed compatibility results](https://www.sheetwrite.dev/docs/reference/compatibility-results/)
for the exact supported features, limits, and test evidence.

## Persistence

Snapshots are the authoritative, JSON-safe persistence boundary. Hosts own
storage; core never embeds a database or endpoint:

```ts
import { createGridFromSnapshot, SyncCoordinator } from "@sheetwrite/core";

const snapshot = await adapter.load("products");
const grid = createGridFromSnapshot(document.querySelector("#grid")!, snapshot);
const sync = new SyncCoordinator(grid, adapter, {
  documentId: "products",
  serverVersion: snapshot.version ?? 0,
});

await sync.ready();
const unsubscribeRemote = sync.subscribe(remoteOperationSource);
saveButton.onclick = () => void sync.flush(); // ordered mutation IDs + acknowledgements

const backup = grid.exportSnapshot();
grid.applyRemoteOperations(remoteOperations); // observable, not dirty or undoable
```

See [Collaboration](https://www.sheetwrite.dev/docs/features/collaboration/)
for the host adapter, pending queue, conflict reload, conservative rebase,
presence, comments, and version history.

## Packages

| Package | Purpose |
|---|---|
| `@sheetwrite/core` | Imperative grid, ribbon, store, formulas, views, export, theming |
| `@sheetwrite/wasm` | Default Rust/WASM engine; installs with the core |
| `@sheetwrite/formulas` | Optional full formula engine with analysis functions |
| `@sheetwrite/xlsx` | Optional XLSX table and workbook backends, installed as an add-on |
| `@sheetwrite/charts` | Optional live chart views and SVG chart drawing |
| `@sheetwrite/queries` | Optional query engine that refreshes a workbook's saved queries into tables |
| `@sheetwrite/formula-assist` | Optional formula bar add-on that suggests the rest of a formula, learned from the workbook |
| `@sheetwrite/react` | React `Sheetwrite` and `SheetwriteGrid` |
| `@sheetwrite/vue` | Vue `Sheetwrite` and `SheetwriteGrid` |
| `@sheetwrite/svelte` | Svelte `Sheetwrite` and `SheetwriteGrid` |

## New in 0.7.0

- **Dashboards.** Pivots, slicers, PivotCharts and KPI cards on one dashboard sheet. Slicers filter every pivot they reach through relationships. See [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/).
- **Data model and measures.** Relate tables one-to-many, pivot over related tables, and write measures with `CALCULATE` and `ALL`. See [Data model](https://www.sheetwrite.dev/docs/features/analysis/data-model/).
- **Sort in place.** Sort commands move the cells in Excel's sort order, as one undoable change. The display-only sort is now the view sort. See [Sort cells in place](https://www.sheetwrite.dev/docs/features/data/data-operations/#sort-cells-in-place).
- **Linked workbooks.** Formulas such as `[Budget.xlsx]Annual!C10` read the values a link saved. See [References, ranges, and named ranges](https://www.sheetwrite.dev/docs/features/formulas/authoring-and-references/#references-ranges-and-named-ranges).
- **Saved queries.** The optional `@sheetwrite/queries` engine refreshes tables from CSV, JSON or host data. XLSX keeps queries as Power Query M. See [Saved queries and refresh](https://www.sheetwrite.dev/docs/features/data/data-operations/#saved-queries-and-refresh).
- **Version history.** Save named versions, compare two versions cell by cell, and restore a workbook, sheet or range. See [Opt-in version archives](https://www.sheetwrite.dev/docs/features/data/persistence/#opt-in-version-archives).
- **Excel editing.** AutoFilter, cut and paste that moves cells, Paste Special, Data Validation, the Format Cells dialog, Excel's keys and AutoComplete. See [AutoFilter](https://www.sheetwrite.dev/docs/features/data/autofilter/), [Editing and clipboard](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/) and [Keyboard shortcuts](https://www.sheetwrite.dev/docs/features/grid/keyboard-shortcuts/).
- **Formula assist.** The optional `@sheetwrite/formula-assist` add-on shows the likely rest of a formula in the formula bar, and Tab takes it. On real workbooks it saves 62.2% of keystrokes. See [Formula assist](https://www.sheetwrite.dev/docs/features/formulas/formula-assist/).
- **One add-on call.** Every add-on installs through `initSheetwrite({ engine, addons })`. The `/register` imports are removed. See [Add-ons install through `initSheetwrite`](https://www.sheetwrite.dev/docs/releases/0.7.0/#add-ons-install-through-initsheetwrite).
- **Faster.** Against 0.6.1, recalculation is 2.8× faster on Linux and 3.1× faster on a Mac, and XLSX import takes 0.64–0.65 of the time. The engine download is 28% (default) and 32% (full) larger. See [Performance](https://www.sheetwrite.dev/docs/releases/0.7.0/#performance).

Read the [full 0.7.0 release notes](https://www.sheetwrite.dev/docs/releases/0.7.0/) and the [upgrade guide](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/) before you upgrade. Older versions are on the [releases page](https://www.sheetwrite.dev/docs/releases/), for example [0.6.1](https://www.sheetwrite.dev/docs/releases/0.6.1/) and [0.6.0](https://www.sheetwrite.dev/docs/releases/0.6.0/).

## Compatibility

2,350 checked examples cover worksheet operations, formulas, workbook tables and
structured references, links, and conditional formatting. Each example is an
original Sheetwrite test or links to the public specification that it uses. The
results show what Sheetwrite does; they do not claim full Excel or Google Sheets
compatibility. See the
[detailed compatibility results](https://www.sheetwrite.dev/docs/reference/compatibility-results/)
and [compatibility limits](https://www.sheetwrite.dev/docs/reference/compatibility-limits/).

## Releases

The [release notes](https://www.sheetwrite.dev/docs/releases/) list new features,
measured performance and upgrade steps. Each package also has a `CHANGELOG.md`,
linked from the root [changelog](CHANGELOG.md). Contributor release instructions
are in [CONTRIBUTING](CONTRIBUTING.md).

## Development

Contributor and CI tooling is pinned to Bun 1.4.4, Rust 1.99.0 with the
`wasm32-unknown-unknown` target, wasm-pack 0.15.0, and cargo-audit 0.22.2.
The Bun engine range in `package.json` describes supported consumers; the
`packageManager` field and `rust-toolchain.toml` define the exact contributor
toolchain. Node 26.12.1 is the CI and development runtime. Vercel hosts the tested
static docs output; it does not install the toolchain or run a build.

Bun 1.4.4 and Node 26.12.1 include the Brotli decoder fix for
[CVE-2026-111497](https://nodejs.org/en/blog/vulnerability/october-2026-security-releases).
The Node 24 consumer target is 24.22.1, which also includes the fix.

```sh
rustup toolchain install
bun install --frozen-lockfile
bun run toolchain:install-wasm-pack
cargo install cargo-audit --version 0.22.2 --locked
```

The canonical clean-output proof builds in a temporary source export and never
deletes working-tree files:

```sh
bun run verify:clean-build
```

For the complete local CI graph, install the browsers once, then run the
non-browser graph and the browser tests. `browser:install` installs Chromium,
Firefox, and WebKit with their operating-system dependencies.

```sh
bun run browser:install
bun run verify:ci
bun run test:browser
```

Focused contributor commands remain available:

```sh
bun run build:packages
bun run typecheck
bun run lint
bun test
bun run build:examples
bun run verify:packed
bun run verify:bundlers
bun run size:report
```

`size:report` records package, bundle, stylesheet, and WASM sizes without enforcing a release ceiling.

The documentation site is available at [www.sheetwrite.dev](https://www.sheetwrite.dev/). See the [changelog](CHANGELOG.md), [support](SUPPORT.md), [security](SECURITY.md), and [contributing](CONTRIBUTING.md) policies in this repository.

For AI-assisted development, point your agent at [`/llms.txt`](https://www.sheetwrite.dev/llms.txt). It links the task-oriented documentation index and [`/llms-full.txt`](https://www.sheetwrite.dev/llms-full.txt), containing every authored guide and all generated API declarations.

Docs deployment uses the tested CI output. See [deployment setup](CONTRIBUTING.md#documentation-deployment)
for the required GitHub secrets and the production branch.
