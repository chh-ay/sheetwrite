---
title: Upgrade to 0.8.0
description: "Upgrade to Sheetwrite 0.8.0: the imports that moved, the package to remove, the add-ons to install, the tokens to replace, and what behaves differently."
added: "0.8.0"
---

Each section lists what changed in 0.8.0 and what replaces it. "Before" code
is 0.7.4 code, and "after" code is 0.8.0 code. From 0.7.0 to 0.7.3, read the notes
of the releases in between too.

## Update packages together

Install 0.8.0 for every `@sheetwrite/*` package that you use. Packages from
different versions are not supported together.

The main API changes, one per row. The sections below show each change in
full.

| 0.7.4 | 0.8.0 |
| --- | --- |
| `require("@sheetwrite/core")`, or a tool that read the `module` field | `import "@sheetwrite/core"`; `main` and `exports` name the ES module files |
| `npm install @sheetwrite/formulas` | Nothing: `@sheetwrite/core` installs `@sheetwrite/wasm`, which computes every function |
| `await initSheetwrite({ engine: formulas })` | `await initSheetwrite()`, or `await initSheetwrite({ engine: { preload: "all" } })` |
| `import type { SheetwriteEngine } from "@sheetwrite/core"` | `import type { EngineFamily, EngineOptions } from "@sheetwrite/core"` |
| `value === "#LOADING!"` | `value === "#GETTING_DATA"` |
| A `switch` over `CellValue.kind` with `literal`, `ref` and `formula` | Add an `error` case |
| A refused operation was dropped and the rest applied | The whole transaction returns `rejected` |
| `grid.getRuntimeResourceSnapshot(operation, phase)` returned the report | It returns a promise of the report |
| An add-on that needed the full engine | `engineFamilies` on the add-on |
| `import { SyncCoordinator } from "@sheetwrite/core"` | `import { SyncCoordinator } from "@sheetwrite/core/sync"` |
| `import { renderChartSvg } from "@sheetwrite/charts"` | `import { renderChartSvg } from "@sheetwrite/charts/svg"` |
| Dashboards showed in every grid | `initSheetwrite({ addons: [dashboardsAddon()] })` |
| The pivot UI showed in every grid | `initSheetwrite({ addons: [pivotsAddon()] })` |
| Following a link only emitted `hyperlink-activate` | The grid opens or goes to the link after the event; `hyperlinkActivation: "event-only"` keeps 0.7.4's |
| `--sheetwrite-tab-font`, `--sheetwrite-tab-hover-bg`, `--sheetwrite-tab-active-bg` | `--sheetwrite-widget-font`, `--sheetwrite-menu-hover`, `--sheetwrite-widget-selection` on `.sheetwrite-tabbar` |
| `--sheetwrite-py`, `--sheetwrite-px`, `--sheetwrite-radius-policy`, `data-size="sm"` | `--sheetwrite-unit`, `--sheetwrite-radius-scale` and the radius roles, `data-density="compact"` |
| `.sheetwrite-segmented` to style Format Cells' tabs | `.sheetwrite-dialog-tabs` and `.sheetwrite-dialog-tab` |
| No stated minimum browser, Node or Bun | Chrome 140, Edge 140, Firefox 133, Safari 18.2, Node 26, Bun 1.4.5 |
| `@sheetwrite/wasm/wasm`, `@sheetwrite/wasm/history/wasm` | `@sheetwrite/wasm/engine.wasm`, `@sheetwrite/wasm/history.wasm` |
| `initSheetwrite({ source: compiledPrimaryModule })` | `initSheetwrite({ source: engineModules })`, or the primary module's URL |
| `capabilities: { protocol: 2, columns }` and `protocol: 2` on each data source page | `capabilities: { columns }` and pages without `protocol` |
| `legacyFullWidthDataSource(loader)` | A data source with `capabilities: { columns: "full-width" }` |
| `{ kind: "number", min: 1, max: 10 }` in a validation rule | `{ kind: "number", comparison: { operator: "between", min: 1, max: 10 } }` |
| `=AVG(…)`, `=POW(…)` | `=AVERAGE(…)`, `=POWER(…)` |

## Load the packages as ES modules

The packages are ES modules only, and their manifests no longer have a
`module` field. `main` and `exports` already named the same ES module files,
so a bundler or Node resolves the same files as before, and a bundler that
read `module` without `exports` falls back to `main`, the same file. Load the
packages with `import`: there is no CommonJS build, so `require` cannot load
them. In a CommonJS file, load them with a dynamic `import()`.

## Remove the formulas package

`@sheetwrite/formulas` is no longer published: its engine is merged into
`@sheetwrite/wasm`, which `@sheetwrite/core` installs. The one engine computes
every function, `LAMBDA`, `GROUPBY` and `PIVOTBY`, pivot table, data model and
custom function. It loads its function families the first time a formula
needs one. Against 0.7.4, an app that used `@sheetwrite/formulas` downloads
about 23% less at first (431,121 B against 561,515 B, Brotli) and about 42%
more once all 15 families have loaded (798,592 B); a page that used the
default engine downloads about 11% more at first (against 389,667 B).
See [Engine families](/docs/start/engine-families/). The `@sheetwrite/formulas`
package on npm will be marked deprecated once 0.8.0 is published; its 0.7.x
versions stay installable.

Before:

```sh partial="0.7.4 install"
npm install @sheetwrite/core @sheetwrite/formulas
```

```js partial="0.7.4 code"
import { initSheetwrite } from "@sheetwrite/core";
import * as formulas from "@sheetwrite/formulas";

await initSheetwrite({ engine: formulas });
```

After:

```sh verify
npm uninstall @sheetwrite/formulas
```

```ts compile title="Initialize the one engine"
import { initSheetwrite } from "@sheetwrite/core";

await initSheetwrite();
```

An explicit `source` location is now always the primary module,
`@sheetwrite/wasm/engine.wasm`; drop a copy of `@sheetwrite/formulas/wasm` from
your public folder. The family modules load from the package's own asset URLs;
see [Runtime initialization](/docs/start/installation/#runtime-initialization).

### The engine's WASM subpaths are renamed

| 0.7.4 | 0.8.0 |
| --- | --- |
| `@sheetwrite/wasm/wasm` | `@sheetwrite/wasm/engine.wasm` |
| `@sheetwrite/wasm/history/wasm` | `@sheetwrite/wasm/history.wasm` |
| Nothing | `@sheetwrite/wasm/families/<family>.wasm`, one per family |

Before:

```js partial="0.7.4 code"
import engineUrl from "@sheetwrite/wasm/wasm?url";
import historyUrl from "@sheetwrite/wasm/history/wasm?url";
```

After:

```js partial="0.8.0 code, Vite asset URLs"
import engineUrl from "@sheetwrite/wasm/engine.wasm?url";
import historyUrl from "@sheetwrite/wasm/history.wasm?url";
```

### Pass the whole compiled engine

`initSheetwrite({ source })` and the adapters' `wasmSource` no longer take a
compiled `WebAssembly.Module` alone: it held only the primary module, and the
families were still fetched and compiled from bytes. Pass the whole engine
compiled instead, `{ engine, families }`, or `engineModules` from
`@sheetwrite/wasm/modules`, which Node, Deno, Bun and Cloudflare Workers load;
see
[The whole engine compiled](/docs/start/installation/#the-whole-engine-compiled).
A URL, `Request`, string or bytes of the primary module work as before. A
compiled engine that lacks a family, or holds something other than a
`WebAssembly.Module`, makes `initSheetwrite()` reject with
`initialization-failed`, naming each family at fault.

Before:

```js partial="0.7.4 code"
const module = await WebAssembly.compileStreaming(fetch(engineUrl));
await initSheetwrite({ source: module });
```

After:

```ts compile title="A compiled engine in 0.8.0"
import { initSheetwrite } from "@sheetwrite/core";
import { engineModules } from "@sheetwrite/wasm/modules";

await initSheetwrite({ source: engineModules });
```

### What goes away with the package

- `@sheetwrite/formulas` and its exports, including `@sheetwrite/formulas/wasm`.
  The same API, with the same names, comes from `@sheetwrite/wasm`.
- The `SheetwriteEngine` type of `@sheetwrite/core`.
- The `engine: formulas` option of `initSheetwrite()`; `engine` now takes
  `{ preload }`.
- The `#NAME?` that 0.7.4's default engine returned for the analysis functions,
  such as `NORM.S.DIST`, `LAMBDA` and `GROUPBY`. They calculate; while their
  family loads, the cell shows `#GETTING_DATA`.

## The engine option is `{ preload }`

`engine` no longer takes an engine module. It takes `EngineOptions`:
`preload` names the families to load with the engine, or `"all"`. Without it, a
family loads when a formula first needs it.

Before:

```js partial="0.7.4 code"
await initSheetwrite({ engine: await import("@sheetwrite/formulas") });
```

After, to keep every function resident from the start as the full engine was:

```ts compile title="Load every family with the engine"
import { initSheetwrite } from "@sheetwrite/core";

await initSheetwrite({ engine: { preload: "all" } });
```

Or load families later, for example before an export:

```ts compile title="Load families when a page needs them"
import { initSheetwrite, loadEngineFamilies } from "@sheetwrite/core";

await initSheetwrite();
await loadEngineFamilies(["stats", "finance"]);
```

Selecting an engine can no longer conflict, so 0.7.4's rule that a second
`initSheetwrite` call with another engine rejects is gone. A later call with
`preload` loads the families that are not loaded yet.

## The SheetwriteEngine type is removed

`SheetwriteEngine`, the type of an engine module, is gone with the option that
took it. Code that typed an engine module types the options or the families
instead.

Before:

```js partial="0.7.4 code"
/** @type {import("@sheetwrite/core").SheetwriteEngine} */
const engine = await import("@sheetwrite/formulas");
```

After:

```ts compile title="Type the engine options"
import { type EngineFamily, type EngineOptions, initSheetwrite } from "@sheetwrite/core";

const REPORT_FAMILIES: readonly EngineFamily[] = ["stats", "finance"];
const engine: EngineOptions = { preload: REPORT_FAMILIES };

await initSheetwrite({ engine });
```

## A function's first use can show #GETTING_DATA

A formula that calls a function of a family that has not loaded yet shows
`#GETTING_DATA`, with the faint loading bar, until the family arrives; then it
calculates. In 0.7.4 the default engine returned `#NAME?` for such a function,
and the full engine calculated it at once. Node loads every family with the
engine, so tests, headless scripts and server rendering see no
`#GETTING_DATA`.

Code that reads a result right after it writes a formula, in a browser, waits
for the family first.

Before:

```js partial="0.7.4 code"
await initSheetwrite({ engine: formulas });
const grid = createGrid(host, { workbook });
grid.applyTransaction({ patches: [{ op: "set", addr, value: { kind: "formula", src: "=XIRR(A1:A4,B1:B4)" } }] });
const irr = grid.store.getCell(addr).resolved;
```

After:

```ts compile title="Load the family before reading its result"
import {
  type CellAddress,
  createGrid,
  initSheetwrite,
  type Workbook,
} from "@sheetwrite/core";

declare const host: HTMLElement;
declare const workbook: Workbook;
declare const addr: CellAddress;

await initSheetwrite({ engine: { preload: ["finance"] } });
const grid = createGrid(host, { workbook });
grid.applyTransaction({
  patches: [{ op: "set", addr, value: { kind: "formula", src: "=XIRR(A1:A4,B1:B4)" } }],
});
export const irr = grid.store.getCell(addr).resolved;
```

A grid redraws a waiting formula by itself; listen to the `change` event to
react when it calculates.

## A loading value is #GETTING_DATA

A value that is still loading, from an engine family or from
[paged data](/docs/concepts/calculation-engine/#paged-data-and-values-still-loading),
is now `#GETTING_DATA`, Excel's name for it, in place of `#LOADING!`. `getCell`
returns it, `ERROR.TYPE` gives 8 for it, and the grid still paints the loading
bar where its text would be. Code that compared a value with `"#LOADING!"`
compares it with `"#GETTING_DATA"`.

| 0.7.4 | 0.8.0 |
| --- | --- |
| `cell.resolved === "#LOADING!"` | `cell.resolved === "#GETTING_DATA"` |
| Typing `#GETTING_DATA` stored text | It stores the error value, which shows its text, not the loading bar |

## getRuntimeResourceSnapshot returns a promise

`grid.getRuntimeResourceSnapshot(...)` and
`SheetwriteStore#getRuntimeResourceSnapshot(...)` return
`Promise<RuntimeResourceSnapshot>`. The first call waits for the engine's
`memory` family. Read the report from a timer or a diagnostics action, never
on an input or render path.

Before:

```js partial="0.7.4 code"
const report = grid.getRuntimeResourceSnapshot("scroll", "settled");
```

After:

```ts prelude="core" partial="requires an initialized grid" title="Await the resource report"
const report = await grid.getRuntimeResourceSnapshot("scroll", "settled");
console.info(report.jsOwners);
```

## Saved pivot output is not displayed

In 0.7.4 the default engine showed a pivot's `savedOutput`, the values that Excel
rendered, without calculating the pivot. No engine shows them in 0.8.0: the
engine's `pivot` family calculates every pivot. It loads as soon as a workbook
has a pivot or a data model. Until it arrives, the pivot's cells stay blank,
`getPivotResult` returns the status `"unavailable"` with no cells, and
`getPivotFields` returns `[]`. `PivotResultView.status` no longer has
`"saved"`. `savedOutput` is still kept in snapshots and written back by XLSX
export.

Before:

```js partial="0.7.4 code"
const result = grid.getPivotResult("summary", "revenue");
if (result?.status === "saved") showSavedValues(result.cells);
```

After:

```ts prelude="core" partial="requires an initialized grid with a pivot" title="Wait for the pivot to compute"
const PIVOT_SHEET = "summary";
const PIVOT_ID = "revenue";

const stop = grid.on("change", () => {
  const result = grid.getPivotResult(PIVOT_SHEET, PIVOT_ID);
  if (result?.status !== "ok") return;
  stop();
  console.info(result.cells);
});
```

## Add-ons declare engine families

An add-on whose hooks call into a family names it in `engineFamilies`, and
`initSheetwrite` loads those families before the add-on's `setup` runs.
`functionsAddon` declares `["functions"]`, so host functions need no engine
selection: in 0.7.4, `createGrid` threw `optional-backend-unavailable` for a grid
with host functions on the default engine.

Before:

```js partial="0.7.4 code"
await initSheetwrite({ engine: formulas, addons: [pivotReportAddon] });
```

After:

```ts compile title="An add-on that needs the pivot family"
import { initSheetwrite, type SheetwriteAddon } from "@sheetwrite/core";

const REPORT_SHEET = "report";
const REVENUE_PIVOT = "revenue";

const pivotReportAddon: SheetwriteAddon = {
  name: "pivotReport",
  engineFamilies: ["pivot"],
  grid({ grid }) {
    return grid.on("change", () => {
      const result = grid.getPivotResult(REPORT_SHEET, REVENUE_PIVOT);
      if (result?.status === "error") console.warn(`The revenue pivot shows ${result.error}`);
    });
  },
};

await initSheetwrite({ addons: [pivotReportAddon] });
```

## Sync and collaboration move to `@sheetwrite/core/sync`

`SyncCoordinator`, `CommentCoordinator`, `PresenceCoordinator`,
`rebaseDocumentOperations` and the types and errors that go with them are no
longer exported from `@sheetwrite/core`. Import them from
`@sheetwrite/core/sync`. Nothing else about them changes. A grid that does not
sync never loads this code, even from a bundled build.

Split each import: keep the grid and persistence names on `@sheetwrite/core`
and take the sync names from `@sheetwrite/core/sync`.

```ts compile title="Import sync from its entry point"
import type { Grid, PersistenceAdapter } from "@sheetwrite/core";
import { rebaseDocumentOperations, SyncCoordinator } from "@sheetwrite/core/sync";

export function connect(grid: Grid, adapter: PersistenceAdapter, documentId: string, serverVersion: number) {
  return new SyncCoordinator(grid, adapter, { documentId, serverVersion });
}
export { rebaseDocumentOperations };
```

These names move:

| Group | Names |
| --- | --- |
| Sync | `SyncCoordinator`, `SyncPendingCapacityError`, `SyncProtocolError`, `DEFAULT_SYNC_COORDINATOR_LIMITS`, and the types `SyncCoordinatorOptions`, `SyncCoordinatorEvent`, `SyncCoordinatorLimits`, `SyncPendingQueueLimits`, `SyncPendingCapacityState`, `SyncStateSnapshot`, `SyncActivityState`, `SyncConnectionState`, `SyncConflictRecovery`, `SyncConflictReloadReason`, `SyncVersionGapRequest`, `SyncProtocolErrorCode`, `PendingCommitStorage`, `PendingCommitLoadOptions` |
| Comments and presence | `CommentCoordinator`, `PresenceCoordinator`, and the types `CommentAdapter`, `CommentAnchor`, `CommentAuthorRef`, `CommentCoordinatorEvent`, `CommentCoordinatorOptions`, `CommentListResult`, `CommentMessage`, `CommentMutation`, `CommentMutationRequest`, `CommentMutationResponse`, `CommentThread`, `VersionedCommentEvent`, `PresenceActor`, `PresenceCoordinatorEvent`, `PresenceCoordinatorOptions`, `PresenceMessage`, `PresencePrivacyOptions`, `PresenceTransport` |
| Rebase | `rebaseDocumentOperations`, and the types `DocumentRebaseResult`, `RebaseConflict`, `RebaseConflictCode` |

The persistence contract stays in `@sheetwrite/core`: `PersistenceAdapter`,
`MemoryPersistenceAdapter`, `PendingCommit`, `VersionedOperation`,
`SyncMutationRecord`, `RemoteOperationSource` and `grid.applyRemoteOperations`.
`IndexedDbPendingCommitStorage` stays in `@sheetwrite/core/browser`.

## A cell write keeps the cell's style

A `set` operation without a `style` now keeps the cell's style, as entering a
value or formula does in Excel. In 0.7.4 it removed the style, so a formula
written over a `mmm yyyy` cell showed a serial such as `46023`. A `set` with a
`style` still replaces the cell's style. To remove it with the write, pass
`style: {}`.

| 0.7.4 | 0.8.0 |
| --- | --- |
| `{ op: "set", addr, value }` removes the style | `{ op: "set", addr, value }` keeps the style |
| | `{ op: "set", addr, value, style: {} }` removes the style |

`setRange` and `setBlock` still write each cell's style as given, as a full
Paste does. Operations saved or synced by 0.7.4 replay with the 0.8.0 meaning.

## Typed error values are a cell value kind

Typing `#N/A`, or another of Excel's ten error values, `#SPILL!`, `#CALC!` and
`#GETTING_DATA` included, in any letter case, now stores an error value, as
Excel does: `ISNA` is `TRUE` for `#N/A`, `SUM` returns it, and the status bar
counts it as an error. In 0.7.4 it was text. A leading apostrophe or the Text
format keeps the entry as text.

`CellValue` has a fourth kind, `{ kind: "error", error: CellErrorCode }`, so a
`switch` or `if` chain over `CellValue.kind` needs an `error` case.
`CELL_ERROR_CODES` lists the ten codes, and `ResolvedCell.error` names the
error a cell holds; its `resolved` is still the error's text.

```ts compile title="Handle the error kind"
import type { CellValue } from "@sheetwrite/core";

export function describeValue(value: CellValue): string {
  switch (value.kind) {
    case "literal":
      return String(value.value ?? "");
    case "error":
      return value.error;
    case "ref":
      return "a reference";
    case "formula":
      return value.src;
  }
}
```

- A packed `setBlock` names its error cells in `block.errors`, as
  `[offset, error]` pairs, and `ClipboardWindowView.errors` lists them in a
  clipboard read.
- Snapshots keep `schemaVersion: 1`, but Sheetwrite 0.7.4 and earlier refuse a
  snapshot that holds a typed error and name the cell value they can't read. A
  0.7.4 peer also rejects a `set` operation whose value is an error, so don't let
  0.7.4 and 0.8.0 clients share a document.
- Direct `@sheetwrite/wasm` callers that read cell kinds: an error is kind 4,
  and a formula moves from kind 4 to kind 8. `CellStore.setError` writes a
  typed error, and the packed block writes take the error kind with the error's
  slot as the entry's number.

## A refused operation rejects the transaction

A transaction now applies all of its operations or none. When the engine
refuses an operation, such as a move that cuts through a table or a PivotTable,
or a sort that would split a merged cell, the whole transaction returns
`rejected`. Its issue holds the operation's `operationIndex`, and the
operations before it are rolled back. No `change` event fires and nothing goes
on the undo stack. This holds for local transactions, remote operations, undo
and redo. In 0.7.4 the refused operation was dropped and the rest applied.

| 0.7.4 | 0.8.0 |
| --- | --- |
| A refused operation among others: `applied`, without it | `rejected`, nothing applied |
| A lone refused operation: `noop` with reason `out-of-bounds` | `rejected` |

An operation whose target no longer exists, or that would change nothing, is
still skipped, and a transaction of only such operations still returns `noop`.

## Data sources no longer carry a protocol number

`DataSourceCapabilities`, `DataSourceRequest` and `DataSourcePage` drop their
`protocol` field. Only `2` was ever accepted, so every data source wrote
`protocol: 2` twice for nothing. Capabilities are now
`{ columns: "windowed" | "full-width" }`, and a page is
`{ start, columns, rows, revision? }`.

TypeScript points at the `protocol` left in capabilities. One left on a page
still compiles and is ignored, so remove it there too. A page without `rows`
and `columns` arrays now fails with the message id
`datasource-page-shape-invalid` instead of `datasource-page-not-protocol-2`,
and `datasource-protocol-2-required` is gone. The context of a
`datasource-error` event no longer carries `protocol`.

Before:

```js partial="0.7.4 code"
const source = {
  capabilities: { protocol: 2, columns: "windowed" },
  async getRows({ start, columns }) {
    return { protocol: 2, start, columns, rows: await loadRows(start, columns) };
  },
};
```

After:

```ts compile title="A data source without a protocol number"
import type { DataSource, RowData } from "@sheetwrite/core";

declare function loadRows(request: { start: number }): Promise<RowData[]>;

export const source: DataSource = {
  capabilities: { columns: "windowed" },
  async getRows(request) {
    return { start: request.start, columns: request.columns, rows: await loadRows(request) };
  },
};
```

## The legacy full-width data source adapter is removed

`legacyFullWidthDataSource`, `LegacyRowLoader` and `LegacyRowPage` are
removed. They adapted the whole-row loaders from before 0.3.0. Write the data
source directly: `capabilities: { columns: "full-width" }`, and a `getRows`
that resolves `{ start, columns: request.columns, rows }`, where each row
holds a value for every key in `request.columns`.

Before:

```js partial="0.7.4 code"
import { legacyFullWidthDataSource } from "@sheetwrite/core";

const source = legacyFullWidthDataSource(loadRows);
```

After:

```ts compile title="A full-width data source"
import type { DataSource, RowData } from "@sheetwrite/core";

declare function loadRows(request: { start: number }): Promise<RowData[]>;

export const source: DataSource = {
  capabilities: { columns: "full-width" },
  async getRows(request) {
    return { start: request.start, columns: request.columns, rows: await loadRows(request) };
  },
};
```

## Validation bounds take a comparison only

Number, date, time and text-length validation conditions no longer take `min`
and `max`; their bounds are a `comparison` only. A lone `min` becomes
`comparison: { operator: "greaterThanOrEqual", value }`, and a lone `max`
becomes `comparison: { operator: "lessThanOrEqual", value }`. A condition
without a `comparison` takes any value of its kind, as before.

TypeScript points at each `min` and `max` in code. A stored document or an
operation that still has them on one of these conditions fails validation with
`invalid-value` at `condition.min` or `condition.max`, instead of turning into
a rule that accepts anything.

Before:

```js partial="0.7.4 code"
const condition = { kind: "number", integer: true, min: 1, max: 250 };
```

After:

```ts compile title="Validation bounds as a comparison"
import type { DataValidationRule, Range } from "@sheetwrite/core";

export function unitsRule(range: Range): DataValidationRule {
  return {
    id: "units",
    range,
    policy: "reject",
    condition: { kind: "number", integer: true, comparison: { operator: "between", min: 1, max: 250 } },
  };
}
```

XLSX import keeps the comparison Excel wrote, and export writes it unchanged,
so Excel's Data Validation shows the same rule after a round trip.

## Formula results that change

More formulas give Excel's results, so a value that 0.7.4 calculated can differ
in 0.8.0. For example:

| Formula | 0.7.4 | 0.8.0, as in Excel |
| --- | --- | --- |
| `=""+1`, `=SUM("",1)` | A number | `#VALUE!` |
| `=AND()`, `=OR()` | `TRUE`, `FALSE` | `#VALUE!` |
| `=COUNT({4,#N/A,8,#DIV/0!})`, `=COUNTA(…)` of the same | `#N/A`, `#N/A` | `2`, `4` |
| `=MATCH(1,{1,1,1},1)` | `1` | `3` |
| `=TRANSPOSE(A1)`, `=SORT(5)` | `#VALUE!` | The value |
| `=SUM(N(A1:A3))` | `#VALUE!` | A1's number |
| `=EDATE(A1:A2,1)` and the other Analysis ToolPak functions given a multi-cell reference | A date for each cell | `#VALUE!`; `=EDATE({1;2},1)` still gives one for each element |
| `=GROUPBY(A2:A9,B2:B9,SUM)` with two row fields, no `total_depth` | Subtotals and a grand total | The grand total only |
| `=GROUPBY(…)` with `field_headers` omitted | Headers | No headers; pass 2 or 3 to show them |
| `=ISBLANK(INDEX(HSTACK(A1,B1),1,1))` with A1 empty | `FALSE` | `TRUE` |
| `=+A1` with the text `"2"` in A1 | `2`, a number | `"2"`, text |

XLSX import reads a formula that the file does not mark as a dynamic array
with Excel's implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns
one value instead of spilling. Entering a formula that Excel refuses, such as
`=PI(1)` or `=ROW(1)`, shows "There's a problem with this formula". The
[0.8.0 notes](/docs/releases/0.8.0/#formulas) list the rest.

## Formulas that Excel refuses are refused everywhere

The engine refuses the formulas Excel refuses at entry, from code, snapshots
and XLSX files as well as typed entry: a built-in function with too few or too
many arguments, an incomplete pair such as `=COUNTIFS(A1:A9)`, and a value
where a function takes only a reference, such as `=COUNTIF(1,1)`,
`=COUNTIF(A1:A3+0,1)`, `=ROW({1})` or `=DSUM(SEQUENCE(3,2),"Units",E1:E2)`.
Calls that can return a reference stay accepted: IF, IFS, SWITCH, CHOOSE,
INDEX, INDIRECT, OFFSET, XLOOKUP, TAKE, DROP, TRIMRANGE, REDUCE, LET and
LAMBDA calls.

| Where the formula comes from | 0.8.0 |
| --- | --- |
| An API call or a snapshot | The cell keeps the formula's text and shows `#VALUE!` |
| XLSX import | The formula is dropped, the cell keeps the value the file saved, and a `formula-loss` warning names it |
| XLSX export of such a cell | The cell's value is written instead, with a `formula-loss` warning |

Excel removes such a formula when it opens a file, so the warning tells you
first. Rewrite the formula in a form Excel takes, such as `=COUNTIF(A1:A3,1)`
in place of `=COUNTIF(A1:A3+0,1)`.

## AVG and POW give #NAME?

The engine no longer knows `AVG` and `POW`, names of its own that Excel does
not have. `=AVG(…)` and `=POW(…)` now give `#NAME?`, as they do in Excel, and
`functionNames()` no longer lists them. Write `AVERAGE` and `POWER` in stored
formulas. XLSX export already wrote those names, so workbooks Sheetwrite
exported are unchanged.

## Defined names follow Excel's rule

Documents and `setNamedRange` operations accept only the names Excel accepts.
The names 0.7.4 also kept, such as `R`, `RC`, `R1C1` or a name past 255
characters, now fail validation with `invalid-value` at
`namedRanges[i].name`. Rename such a name before loading the document, for
example `R` to `R_`.

## Pivot IDs take at most 128 characters

Pivot IDs take at most 128 characters, as table, chart and hyperlink IDs do;
a longer one fails validation with `invalid-value` at `pivots[i].id`. Shorten
longer pivot IDs before loading the document. XLSX import names pivots well
inside the limit.

## The dropdown class styles Sheetwrite's dropdown

Every dropdown in Sheetwrite's dialogs, panels and menus is now Sheetwrite's
own instead of the browser's `<select>`. `.sheetwrite-select` styles that
dropdown's button, which holds a `.sheetwrite-label` and a
`.sheetwrite-chevron`, and its list is a `.sheetwrite-dropdown` menu. CSS that
styled a native `<select>` inside `.sheetwrite-select` no longer applies.

## Format Cells' tabs and disabled menu rows

Format Cells' tabs are an underline strip, `.sheetwrite-dialog-tabs` with a
`.sheetwrite-dialog-tab` for each tab, instead of a segmented control. A host
that styled them through `.sheetwrite-segmented` restyles them through the new
classes.

Disabled context menu rows take the disabled text colour and are no longer
faded: `--sheetwrite-menu-disabled-opacity` now defaults to `1`. Set it to fade
them as well.

## Links open by default

Following a link now does what Excel does. Ctrl+click (Cmd+click on macOS),
a tap on touch, the cell menu's **Open Hyperlink** and
`grid.activateHyperlink()` open an `http:`, `https:` or `mailto:` link in a new tab,
with `noopener,noreferrer`, and go to a link into the workbook, selecting its
cells. In 0.7.4 the grid only emitted `hyperlink-activate` and left the link to
the host. The event still comes first, and its new `preventDefault()` keeps
the grid from following the link.

| 0.7.4 | 0.8.0 |
| --- | --- |
| No `hyperlinkActivation`: only the event | No `hyperlinkActivation` (or `"open"`): the event, then the grid opens or goes to the link |
| A `hyperlink-activate` listener that opens the link | Call `event.preventDefault()` in it, or set `hyperlinkActivation: "event-only"` |
| `hyperlinkActivation: "internal-navigation"` | Unchanged: goes to internal links, opens no external one |

A host that opens links itself keeps its 0.7.4 behavior with
`hyperlinkActivation: "event-only"`. Or it keeps the default and takes over
only the links it handles:

```ts compile title="Open mail links in the host"
import { createGrid, initSheetwrite, type Workbook } from "@sheetwrite/core";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
const workbook: Workbook = {
  activeSheet: "s1",
  sheets: [
    {
      id: "s1",
      name: "Sheet1",
      rowCount: 10,
      columns: [{ key: "contact", header: "Contact", width: 200, type: "text" }],
    },
  ],
};

await initSheetwrite();
const grid = createGrid(host, { workbook });
grid.on("hyperlink-activate", (event) => {
  if (event.target.kind === "external" && event.target.href.startsWith("mailto:")) {
    event.preventDefault();
    host.dispatchEvent(new CustomEvent("compose-mail", { detail: event.target.href }));
  }
});
```

## Chart drawing moves to `@sheetwrite/charts/svg`

`renderChartSvg`, `createChartRenderer` and the types `ChartSize` and
`ChartSvgOptions` are no longer exported from `@sheetwrite/charts`. Import them
from `@sheetwrite/charts/svg`. Nothing else about them changes.

`chartsAddon()`, `createChartViewCache` and the chart types stay in
`@sheetwrite/charts`. An app that installs the add-on needs no change: the
add-on loads the drawing code when a grid first draws a chart. Before, a build
that imported the package root from two places, such as the add-on at startup
and `renderChartSvg` on a lazy route, could load the drawing code at startup
with some bundlers (Vite 8, for one). The root entry no longer holds it.

```ts compile title="Import chart drawing from its entry point"
import type { ChartView } from "@sheetwrite/charts";
import { renderChartSvg } from "@sheetwrite/charts/svg";

export function showChart(host: HTMLElement, view: ChartView) {
  host.replaceChildren(renderChartSvg(view, { width: 320, height: 200 }));
}
```

## Dashboards come with an add-on

The dashboard view and the **Insert › Dashboard** commands (New Dashboard and
KPI Card) are the dashboards add-on, exported from `@sheetwrite/core/dashboards`,
so a page that shows no dashboards no longer carries them. Install it to keep
dashboards as they were:

```ts compile title="Install the dashboards add-on"
import { initSheetwrite } from "@sheetwrite/core";
import { dashboardsAddon } from "@sheetwrite/core/dashboards";

await initSheetwrite({ addons: [dashboardsAddon()] });
```

Without it, dashboard sheets are still kept: snapshots, undo, sync, XLSX,
`grid.addSheet({ kind: "dashboard" })` and `grid.actions.newDashboard()` work
as before, but a dashboard sheet shows no items and the ribbon and toolbar
have no Dashboard group. A custom toolbar item `{ action: "newDashboard" }`
shows only with the add-on.

## Chart commands come with the charts add-on

**Insert › Chart**, **PivotChart**, the **Chart Design** tab, the chart panel,
and a chart's **Edit chart**, **Format Chart Area…** and **Chart Elements** now
show only once `chartsAddon()` from `@sheetwrite/charts` is installed. In 0.7.4
they showed in every grid, and without the add-on a new chart was a frame with
its title. Charts in a document are unchanged without the add-on: they are
kept, saved, synchronized and exported, show as frames with their titles, and
can be deleted. An app that installs the add-on needs no change.

## The pivot UI comes with an add-on

The pivot UI is the pivots add-on, exported from `@sheetwrite/core/pivots`,
so a page that edits no pivots no longer carries it: the PivotTable Fields
panel, the PivotTable menu, the field and +/- buttons, Show Details, typed
item names, GETPIVOTDATA pointing, the pivot dialogs, the PivotTable Analyze
and Design tabs, **Insert › PivotTable** and **Recommended PivotTables**,
**PivotChart**, **Insert › Slicer** and **Timeline**, the Slicer and Timeline
tabs, a PivotChart's field buttons, the data model's panels (**Data Model**,
**Relationships**, **Measures**) and `grid.actions.showPivotFields()`.
Install it to keep them:

```ts compile title="Install the pivots add-on"
import { initSheetwrite } from "@sheetwrite/core";
import { pivotsAddon } from "@sheetwrite/core/pivots";

await initSheetwrite({ addons: [pivotsAddon()] });
```

Pivots themselves are unchanged without it: `setPivot`, `getPivotResult`,
`getPivotFields`, their output, styles and column fit, undo, sync and XLSX
work as before. Without the add-on, a pivot's output opens no cell editor on
a double-click, refuses an entry typed over it, offers Copy and Format Cells
in its cell menu, and a formula that points at it gets a plain reference
instead of `GETPIVOTDATA`. Slicers and timelines still show, and filter when
their buttons are clicked.

## Errors carry stable message ids

A `SheetwriteError` that Sheetwrite writes now carries a `messageId`, such as
`"addon-listed-twice"`, that names the exact failure. The [errors
reference](/docs/reference/errors/) lists every id. This is additive: `code`
and the English `message` are unchanged.

## Chart colors follow the workbook theme

Charts take Excel's colors: the six accents of the workbook theme, then
darker and lighter variations of them. An imported workbook keeps its theme's
colors in `workbook.themeColors`; a new one uses Excel's default Office
theme. The stylesheet no longer declares `--sheetwrite-chart-1` to `-8`; its
default colors are `--sheetwrite-chart-default-1` to `-6`.

A host that set `--sheetwrite-chart-1` to `-6` keeps its colors, which win
over the workbook theme. `--sheetwrite-chart-7` and `-8` no longer do
anything: the seventh series onward takes variations of the first six.

## The deprecated tab style tokens are removed

The three sheet tab variables that 0.7.2 deprecated no longer do anything.
The tab bar reads the general widget tokens, so set those on the bar to style
its tabs alone:

| 0.7.4 | 0.8.0 |
| --- | --- |
| `--sheetwrite-tab-font` | `--sheetwrite-widget-font` on `.sheetwrite-tabbar`; the size stays one step up the type scale (`--sheetwrite-text-subtitle`) |
| `--sheetwrite-tab-hover-bg` | `--sheetwrite-menu-hover` on `.sheetwrite-tabbar` |
| `--sheetwrite-tab-active-bg` | `--sheetwrite-widget-selection` on `.sheetwrite-tabbar` |

In the spreadsheet shell, the bar is `.sheetwrite-shell-bottom-row`.

```css partial="host-scoped visual override" title="Style the sheet tabs in 0.8.0"
.sheetwrite-tabbar {
  --sheetwrite-widget-font: 500 14px "Inter", sans-serif;
  --sheetwrite-menu-hover: #eef2ff;
  --sheetwrite-widget-selection: #dbe4ff;
}
```

## The density, corner and type inputs are replaced

The stylesheet now builds every length from one unit, in named steps, and
every corner from a radius scale with a role for each kind of surface. The
inputs that drove the old formulas are gone; set the new ones instead:

| 0.7.4 | 0.8.0 |
| --- | --- |
| `--sheetwrite-py`, `--sheetwrite-px` (padding, the density) | `--sheetwrite-unit` (4 px at a 13 px font): every space, check box and corner is a multiple of it. Controls keep the targets (`--sheetwrite-target-fine`, 32 px); `data-density="compact"` on a widget or a `.sheetwrite-scope` gives 24 px controls |
| `--sheetwrite-radius-policy` (a fraction of half a control's height) | `--sheetwrite-radius-scale` (`1` by default, `0` square), or one role: `--sheetwrite-radius-mark`, `-control`, `-frame` or `-overlay` (2, 4, 6 and 8 px) |
| `--sheetwrite-type-ratio` | Nothing: captions, labels, subtitles and titles are 11, 12, 14 and 16 px at a 13 px body (`--sheetwrite-font-size`) |
| `data-size="sm"` on a primitive or a scope | `data-density="compact"` |

Derived tokens a stylesheet of yours reads were renamed to their tier:

| 0.7.4 | 0.8.0 |
| --- | --- |
| `--sheetwrite-space-1`, `-2`, `-3`, `-4`, `-6`, `-8`, `--sheetwrite-inset` | `--sheetwrite-space-xs`, `-sm`, `-md`, `-lg`, `-2xl`, `-3xl`, `--sheetwrite-space-xs` (also `-2xs`, `-xl`) |
| `--sheetwrite-text-xs`, `-sm`, `-md`, `-lg`, `-xl` | `--sheetwrite-text-caption`, `-label`, `-body`, `-subtitle`, `-title` |
| `--sheetwrite-line-height` | `--sheetwrite-leading-tight` (also `--sheetwrite-leading-body`) |
| `--sheetwrite-control-height`, `--sheetwrite-chip-min`, `--sheetwrite-check-size` | `--sheetwrite-size-control`, `--sheetwrite-size-compact`, `--sheetwrite-size-check` |
| `--sheetwrite-radius`, `--sheetwrite-radius-surface`, `--sheetwrite-radius-lg` | `var(--sheetwrite-radius-control, var(--sheetwrite-radius-sm))`, the frame or overlay role, `var(--sheetwrite-radius-overlay, var(--sheetwrite-radius-lg))` |
| `--sheetwrite-color-ink`, `-line`, `-raised`, `-muted` | `--sheetwrite-color-text`, `-border-subtle`, `-surface-subtle`, `-text-tertiary` |
| `--sheetwrite-color-hover`, `-active`, `-selected`, `-pressed` | `--sheetwrite-color-fill-hover`, `-fill-pressed`, `-fill-selected`, `-fill-on` |
| `--sheetwrite-color-edge`, `-edge-hover`, `-disabled` | `--sheetwrite-color-border-strong`, `-border-strong-hover`, `-border-disabled` |
| `--sheetwrite-color-on-accent`, `-on-danger`, `-danger-ink`, `-accent-active` | `--sheetwrite-color-text-on-accent`, `-text-on-danger`, `-text-danger`, `-accent-pressed` |
| `--sheetwrite-shadow-sm`, `-md`, `-lg` | `--sheetwrite-elevation-1`, `-2`, `-3` |
| `--sheetwrite-ease` | `--sheetwrite-ease-standard` (also `-enter`, `-exit`) |

```css partial="host-scoped visual override" title="Roomier, squarer controls in 0.8.0"
.my-app .sheetwrite {
  /* 0.7.4: --sheetwrite-py: 0.65em; --sheetwrite-px: 1em; --sheetwrite-radius-policy: 0.2; */
  --sheetwrite-unit: 5px;
  --sheetwrite-radius-scale: 0.5;
}
```

## Browsers and Node have a stated minimum

0.8.0 needs Chrome 140, Edge 140, Firefox 133, Safari 18.2 (on macOS and
iOS), Node 26 or Bun 1.4.5, or later versions.
[Supported browsers](/docs/start/installation/#supported-browsers) has the
table. 0.7.4 stated no minimum and ran on older versions, Node 24 among them.

On an older runtime `initSheetwrite()` rejects with a `SheetwriteError` whose
`code` is `"unsupported-runtime"`, before it downloads the engine; in 0.7.4 an
old browser failed later, at the first built-in it lacked. A host that still
serves such browsers can catch that code and show its own message, or stay on
0.7.4. Move servers and scripts that load `@sheetwrite/*` packages to Node 26,
the long-term support line. Node 25 is past its end of life and not supported.
Bun is supported from 1.4.5, the version Sheetwrite is tested on.

```ts compile title="Tell an old browser apart"
import { initSheetwrite, isSheetwriteError } from "@sheetwrite/core";

try {
  await initSheetwrite();
} catch (error) {
  if (!isSheetwriteError(error) || error.code !== "unsupported-runtime") throw error;
  document.body.textContent = "This page needs a newer browser.";
}
```

## Other changes

- A grid opens with a cell selected, as Excel does: each sheet's saved active cell, or else its
  top-left cell that shows, usually A1. In 0.7.4 it opened with nothing selected. A host that
  wants another starting cell calls `setSelection`, which replaces it.
- `grid.addSheet()` without an `id` no longer reuses the ID of a sheet removed earlier in the
  session; pass an `id` if your code depends on a specific one.

## Pictures are part of the workbook

0.8.0 has [pictures](/docs/features/grid/pictures/): `Sheet.pictures`, with
their images in `Workbook.media`. Two things change for existing hosts:

| 0.7.4 | 0.8.0 |
| --- | --- |
| A picture in an opened XLSX file is a kept part: it shows nowhere in the grid, and an edit of its sheet's rows or columns drops it from the saved file. | The picture opens in the grid and moves with its cells as its placement says. Linked, cropped, turned and grouped pictures, and images in other formats, stay kept parts. |
| Ctrl+V of an image, with no cells copied, pastes nothing or the image's text. | It inserts the image as a picture at the active cell. |

A host that saves snapshots of its own keeps `media` and `pictures` with
the rest of the snapshot. A host that reads `workbook.xlsxSource` to find
pictures reads `Sheet.pictures` instead.

## Charts in workbooks written before 0.8.0

Reading back a workbook Sheetwrite wrote before 0.8.0 no longer clears the
defaults that writer put in its charts: a legend it wrote on the right reads as
`legend: "right"`, and a line series it wrote without a marker reads with an
automatic marker (`marker: {}`). Workbooks written by 0.8.0 read back as
before. Set `legend` or `marker` yourself if you want the chart's defaults
back.

## Version history checks archived IDs as it checks new ones

Version history checks archived commits by the same rule as new ones: a
mutation, author or restored version ID of at most 256 UTF-8 bytes. An archive
written before 0.7.0 that holds a longer ID, such as one of 129 `é`, now fails
to replay with an `integrity` `HistoryError`. Document IDs keep their bound of
256 UTF-16 code units.

## Pending commits from 0.1.0 are dropped

`IndexedDbPendingCommitStorage` no longer migrates pending commits stored by
0.1.0. A database still in the 0.1.0 layout opens with an empty queue, and its
old records are dropped rather than replayed. Commits stored by any later
version load as before. Nothing in your code changes.

## Upgrade from earlier versions

Upgrading from 0.6 or earlier, follow
[Upgrade to 0.7.0](/docs/start/upgrade-to-0-7-0/) first.
