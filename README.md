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

const products = [
  { name: "Notebook", price: 12.5 },
  { name: "Pen", price: 2.25 },
];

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

`SheetwriteGrid` remains the advanced component for explicit `workbook` plus `data`/`datasource`. A change to a reset-bound input replaces the grid: `workbook`, `data`, `datasource`, `datasourceStorage`, `renderer`, `workerUrl`, `presentation`, `renderers`, `editors`, `protectionResolver`, `mutationPolicy`, `transactionResourceLimits`, `hyperlinkActivation`, and `addons`. Live inputs update the current grid: `theme`, `readOnly`, `config`, `overscan`, and `minColumns`. See [Pick the ownership model](https://www.sheetwrite.dev/docs/frameworks/lifecycle/#pick-the-ownership-model).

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

const host = document.querySelector<HTMLElement>("#grid")!;
host.style.height = "420px"; // the grid fills its host, so give the host a height

const grid = createGrid(host, {
  workbook,
  data: {
    rowCount: 2,
    columns: { name: ["Notebook", "Pen"], price: [12.5, 2.25] },
  },
});

// When the host is removed from the page:
// grid.destroy();
```

Call `initSheetwrite()` with no arguments; you can call it more than once. To load the WASM file yourself, for example with a bundler that cannot resolve it, see [Installation](https://www.sheetwrite.dev/docs/start/installation/).

## Formula engine

The engine, `@sheetwrite/wasm`, installs with the core and computes every function, `LAMBDA`, `GROUPBY` and `PIVOTBY`, pivot table and data model. The first download holds the common functions. Families such as statistics, finance, text and pivot tables load the first time a formula needs them; until its family arrives, the formula shows `#GETTING_DATA` and then recalculates. Node loads every family with the engine.

To load families before the first formula needs them, name them, or `"all"`:

```ts
import { initSheetwrite } from "@sheetwrite/core";

await initSheetwrite({ engine: { preload: ["stats", "finance"] } });
```

See [Engine families](https://www.sheetwrite.dev/docs/start/engine-families/), [Analysis formulas](https://www.sheetwrite.dev/docs/features/formulas/analysis-formulas/) and the [function reference](https://www.sheetwrite.dev/docs/reference/formula-functions/).

## Add optional add-ons

Charts, XLSX, saved queries and formula assist are optional packages. Core does
not depend on them. Install the packages the app uses:

```sh
npm install @sheetwrite/charts @sheetwrite/xlsx @sheetwrite/queries @sheetwrite/formula-assist
```

Then install their add-ons in one `initSheetwrite` call before you create a
Grid:

```ts
import { chartsAddon } from "@sheetwrite/charts";
import { initSheetwrite } from "@sheetwrite/core";
import { formulaAssistAddon } from "@sheetwrite/formula-assist";
import { queriesAddon } from "@sheetwrite/queries";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({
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
import { createGridFromSnapshot } from "@sheetwrite/core";
import { SyncCoordinator } from "@sheetwrite/core/sync";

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
| `@sheetwrite/wasm` | Rust/WASM engine with every function, loaded by family; installs with the core |
| `@sheetwrite/xlsx` | Optional XLSX table and workbook backends, installed as an add-on |
| `@sheetwrite/charts` | Optional live chart views and SVG chart drawing |
| `@sheetwrite/queries` | Optional query engine that refreshes a workbook's saved queries into tables |
| `@sheetwrite/formula-assist` | Optional formula bar add-on that suggests the rest of a formula, learned from the workbook |
| `@sheetwrite/react` | React `Sheetwrite` and `SheetwriteGrid` |
| `@sheetwrite/vue` | Vue `Sheetwrite` and `SheetwriteGrid` |
| `@sheetwrite/svelte` | Svelte `Sheetwrite` and `SheetwriteGrid` |

## What's new

The current release is 0.7.2. Highlights of the 0.7 releases:

- **Dialogs and Find & Replace (0.7.2).** Every dialog shares one layout with one primary button, and the Find & Replace bar shows the match count and lists Find All results in a table.
- **No blank screen while loading (0.7.2).** Adapters show a skeleton before the grid mounts, and cells that have not loaded show a placeholder. See [Loading states and skeletons](https://www.sheetwrite.dev/docs/frameworks/lifecycle/#loading-states-and-skeletons).
- **One set of CSS tokens (0.7.2).** A few tokens size and color every control, and `Theme` has an `accent` color.
- **Plain-value engine helpers (0.7.2).** `setSparseCells`, `formulasToXlsx` and the other helpers take one string per cell or formula. See [Call the engine directly](https://www.sheetwrite.dev/docs/start/engine-families/#call-the-engine-directly).
- **Side panels (0.7.1).** One layout for every side panel, resizable panel width, and full-width panels on phones.
- **Dashboards, data model and measures (0.7.0).** Pivots, slicers, PivotCharts and KPI cards on one sheet, over related tables, with `CALCULATE` measures. See [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/).
- **Excel editing (0.7.0).** Sort in place, AutoFilter, cut and paste that moves cells, Paste Special, Data Validation, Format Cells and Excel's keys. See [Editing and clipboard](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/).
- **Version history and saved queries (0.7.0).** Named versions you can compare and restore, and the optional `@sheetwrite/queries` engine. See [Opt-in version archives](https://www.sheetwrite.dev/docs/features/data/persistence/#opt-in-version-archives).

Each release has notes with an upgrade checklist on the [releases page](https://www.sheetwrite.dev/docs/releases/). Coming from 0.6, read the [upgrade guide](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/) first.

## Compatibility

Checked examples cover worksheet operations, formulas, workbook tables and
structured references, links, and conditional formatting. Each example is an
original Sheetwrite test or compares Sheetwrite's result with an expected value
cited from a public specification, such as Excel's documentation; Excel itself
is not run. The results show what Sheetwrite does; they do not claim full Excel
or Google Sheets compatibility. See the
[detailed compatibility results](https://www.sheetwrite.dev/docs/reference/compatibility-results/)
and [compatibility limits](https://www.sheetwrite.dev/docs/reference/compatibility-limits/).

## Releases

The [release notes](https://www.sheetwrite.dev/docs/releases/) list new features,
measured performance and upgrade steps. Each package also has a `CHANGELOG.md`,
linked from the root [changelog](CHANGELOG.md). Contributor release instructions
are in [CONTRIBUTING](CONTRIBUTING.md).

## Contributing

Contributions are always welcome: bug reports, docs fixes, Excel differences and features.
[CONTRIBUTING.md](CONTRIBUTING.md) has the setup and the checks to run, and everyone who takes
part agrees to the [Code of Conduct](CODE_OF_CONDUCT.md). Report security vulnerabilities
privately, as [SECURITY.md](SECURITY.md) describes.

## Development

Contributor and CI tooling is pinned to Bun 1.4.5, Rust 1.100.1 with the
`wasm32-unknown-unknown` target, wasm-pack 0.15.1, and cargo-audit 0.23.0.
The Bun engine range in `package.json` describes supported consumers; the
`packageManager` field and `rust-toolchain.toml` define the exact contributor
toolchain. Node 26.14.0 is the CI and development runtime. Vercel hosts the tested
static docs output; it does not install the toolchain or run a build.

Bun 1.4.5 and Node 26.14.0 include the Brotli decoder fix for
[CVE-2026-111497](https://nodejs.org/en/blog/vulnerability/october-2026-security-releases).
Consumers need Node 25 or later: Node 24 lacks the `Uint8Array` base64 and hex
methods the packages call. [Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers)
lists every runtime.

```sh
rustup toolchain install
bun install --frozen-lockfile
bun run toolchain:install-wasm-pack
cargo install cargo-audit --version 0.23.0 --locked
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
