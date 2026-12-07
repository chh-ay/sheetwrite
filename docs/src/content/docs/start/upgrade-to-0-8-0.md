---
title: Upgrade to 0.8.0
description: Move the sync, collaboration and rebase imports to @sheetwrite/core/sync and the chart drawing imports to @sheetwrite/charts/svg, remove @sheetwrite/formulas, preload engine families, await the resource report, install the dashboards add-on, and review the behavior that changes in 0.8.0.
added: "0.8.0"
---

Each section lists what changed in 0.8.0 and what replaces it. "Before" code
is 0.7 code, and "after" code is 0.8.0 code.

## Update packages together

Install 0.8.0 for every `@sheetwrite/*` package that you use. Packages from
different versions are not supported together.

The main API changes, one per row. The sections below show each change in
full.

| 0.7 | 0.8.0 |
| --- | --- |
| `npm install @sheetwrite/formulas` | Nothing: `@sheetwrite/core` installs `@sheetwrite/wasm`, which computes every function |
| `await initSheetwrite({ engine: formulas })` | `await initSheetwrite()`, or `await initSheetwrite({ engine: { preload: "all" } })` |
| `import type { SheetwriteEngine } from "@sheetwrite/core"` | `import type { EngineFamily, EngineOptions } from "@sheetwrite/core"` |
| A `switch` over `CellValue.kind` with `literal`, `ref` and `formula` | Add an `error` case |
| A refused operation was dropped and the rest applied | The whole transaction returns `rejected` |
| `grid.getRuntimeResourceSnapshot(operation, phase)` returned the report | It returns a promise of the report |
| An add-on that needed the full engine | `engineFamilies` on the add-on |
| `import { SyncCoordinator } from "@sheetwrite/core"` | `import { SyncCoordinator } from "@sheetwrite/core/sync"` |
| `import { renderChartSvg } from "@sheetwrite/charts"` | `import { renderChartSvg } from "@sheetwrite/charts/svg"` |
| Dashboards showed in every grid | `initSheetwrite({ addons: [dashboardsAddon()] })` |

## Remove the formulas package

`@sheetwrite/formulas` is no longer published. The one engine,
`@sheetwrite/wasm`, computes every function, `LAMBDA`, `GROUPBY` and `PIVOTBY`,
pivot table, data model and custom function. It loads its function families
the first time a formula needs one, so the first download stays at the size of
the 0.7 default engine. See [Engine families](/docs/start/engine-families/).

Before:

```sh partial="0.7 install"
npm install @sheetwrite/core @sheetwrite/formulas
```

```js partial="0.7 code"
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

An explicit `source` is now always the primary module, `@sheetwrite/wasm/wasm`;
drop a copy of `@sheetwrite/formulas/wasm` from your public folder. The family
modules load from the package's own asset URLs; see
[Runtime initialization](/docs/start/installation/#runtime-initialization).

### What goes away with the package

- `@sheetwrite/formulas` and its exports, including `@sheetwrite/formulas/wasm`.
  The same API, with the same names, comes from `@sheetwrite/wasm`.
- The `SheetwriteEngine` type of `@sheetwrite/core`.
- The `engine: formulas` option of `initSheetwrite()`; `engine` now takes
  `{ preload }`.
- The `#NAME?` that the 0.7 default engine returned for the analysis functions,
  such as `NORM.S.DIST`, `LAMBDA` and `GROUPBY`. They calculate; while their
  family loads, the cell shows `#LOADING!`.

## The engine option is `{ preload }`

`engine` no longer takes an engine module. It takes `EngineOptions`:
`preload` names the families to load with the engine, or `"all"`. Without it, a
family loads when a formula first needs it.

Before:

```js partial="0.7 code"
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

Selecting an engine can no longer conflict, so the 0.7 rule that a second
`initSheetwrite` call with another engine rejects is gone. A later call with
`preload` loads the families that are not loaded yet.

## The SheetwriteEngine type is removed

`SheetwriteEngine`, the type of an engine module, is gone with the option that
took it. Code that typed an engine module types the options or the families
instead.

Before:

```js partial="0.7 code"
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

## A function's first use can show #LOADING!

A formula that calls a function of a family that has not loaded yet shows
`#LOADING!`, with the faint loading bar, until the family arrives; then it
calculates. In 0.7 the default engine returned `#NAME?` for such a function,
and the full engine calculated it at once. Node loads every family with the
engine, so tests, headless scripts and server rendering see no `#LOADING!`.

Code that reads a result right after it writes a formula, in a browser, waits
for the family first.

Before:

```js partial="0.7 code"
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

## getRuntimeResourceSnapshot returns a promise

`grid.getRuntimeResourceSnapshot(...)` and
`SheetwriteStore#getRuntimeResourceSnapshot(...)` return
`Promise<RuntimeResourceSnapshot>`. The first call waits for the engine's
`memory` family. Read the report from a timer or a diagnostics action, never
on an input or render path.

Before:

```js partial="0.7 code"
const report = grid.getRuntimeResourceSnapshot("scroll", "settled");
```

After:

```ts prelude="core" partial="requires an initialized grid" title="Await the resource report"
const report = await grid.getRuntimeResourceSnapshot("scroll", "settled");
console.info(report.jsOwners);
```

## Saved pivot output is not displayed

In 0.7 the default engine showed a pivot's `savedOutput`, the values that Excel
rendered, without calculating the pivot. No engine shows them in 0.8.0: the
engine's `pivot` family calculates every pivot. It loads as soon as a workbook
has a pivot or a data model. Until it arrives, the pivot's cells stay blank,
`getPivotResult` returns the status `"unavailable"` with no cells, and
`getPivotFields` returns `[]`. `PivotResultView.status` no longer has
`"saved"`. `savedOutput` is still kept in snapshots and written back by XLSX
export.

Before:

```js partial="0.7 code"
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
selection: in 0.7, `createGrid` threw `optional-backend-unavailable` for a grid
with host functions on the default engine.

Before:

```js partial="0.7 code"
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
value or formula does in Excel. In 0.7 it removed the style, so a formula
written over a `mmm yyyy` cell showed a serial such as `46023`. A `set` with a
`style` still replaces the cell's style. To remove it with the write, pass
`style: {}`.

| 0.7 | 0.8.0 |
| --- | --- |
| `{ op: "set", addr, value }` removes the style | `{ op: "set", addr, value }` keeps the style |
| | `{ op: "set", addr, value, style: {} }` removes the style |

`setRange` and `setBlock` still write each cell's style as given, as a full
Paste does. Operations saved or synced by 0.7 replay with the 0.8.0 meaning.

## Typed error values are a cell value kind

Typing `#N/A`, or another of Excel's seven error constants, now stores an
error value, as Excel does: `ISNA` is `TRUE` for it, `SUM` returns it, and the
status bar counts it as an error. In 0.7 it was text. A leading apostrophe or
the Text format keeps the entry as text, and Excel's newer errors, such as
`#SPILL!`, stay text when typed.

`CellValue` has a fourth kind, `{ kind: "error", error: CellErrorCode }`, so a
`switch` or `if` chain over `CellValue.kind` needs an `error` case.
`CELL_ERROR_CODES` lists the seven codes, and `ResolvedCell.error` names the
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
- Snapshots keep `schemaVersion: 1`, but Sheetwrite 0.7 refuses a snapshot that
  holds a typed error and names the cell value it can't read. A 0.7 peer also
  rejects a `set` operation whose value is an error, so don't let 0.7 and 0.8.0
  clients share a document.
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
and redo. In 0.7 the refused operation was dropped and the rest applied.

| 0.7 | 0.8.0 |
| --- | --- |
| A refused operation among others: `applied`, without it | `rejected`, nothing applied |
| A lone refused operation: `noop` with reason `out-of-bounds` | `rejected` |

An operation whose target no longer exists, or that would change nothing, is
still skipped, and a transaction of only such operations still returns `noop`.

## Formula results that change

More formulas give Excel's results, so a value that 0.7 calculated can differ
in 0.8.0. For example:

| Formula | 0.7 | 0.8.0, as in Excel |
| --- | --- | --- |
| `=""+1`, `=SUM("",1)` | A number | `#VALUE!` |
| `=AND()`, `=OR()` | `TRUE`, `FALSE` | `#VALUE!` |
| `=COUNT({4,#N/A,8,#DIV/0!})`, `=COUNTA(…)` of the same | `#N/A`, `#N/A` | `2`, `4` |
| `=MATCH(1,{1,1,1},1)` | `1` | `3` |
| `=TRANSPOSE(A1)`, `=SORT(5)` | `#VALUE!` | The value |
| `=SUM(N(A1:A3))` | `#VALUE!` | A1's number |

XLSX import reads a formula that the file does not mark as a dynamic array
with Excel's implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns
one value instead of spilling. Entering a formula that Excel refuses, such as
`=PI(1)` or `=ROW(1)`, shows "There's a problem with this formula"; files and
API calls that hold one still load, and the cell shows `#VALUE!`. The
[0.8.0 notes](/docs/releases/0.8.0/#formulas) list the rest.

## The dropdown class styles Sheetwrite's dropdown

Every dropdown in Sheetwrite's dialogs, panels and menus is now Sheetwrite's
own instead of the browser's `<select>`. `.sheetwrite-select` styles that
dropdown's button, which holds a `.sheetwrite-label` and a
`.sheetwrite-chevron`, and its list is a `.sheetwrite-dropdown` menu. CSS that
styled a native `<select>` inside `.sheetwrite-select` no longer applies.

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
show only once `chartsAddon()` from `@sheetwrite/charts` is installed. In 0.7
they showed in every grid, and without the add-on a new chart was a frame with
its title. Charts in a document are unchanged without the add-on: they are
kept, saved, synchronized and exported, show as frames with their titles, and
can be deleted. An app that installs the add-on needs no change.

## Errors carry stable message ids

A `SheetwriteError` that Sheetwrite writes now carries a `messageId`, such as
`"addon-listed-twice"`, that names the exact failure. The [errors
reference](/docs/reference/errors/) lists every id. This is additive: `code`
and the English `message` are unchanged.

## Upgrade from earlier versions

Upgrading from 0.6 or earlier, follow
[Upgrade to 0.7.0](/docs/start/upgrade-to-0-7-0/) first.
