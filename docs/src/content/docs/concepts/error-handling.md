---
title: Error handling
description: Typed failures, stable codes, recovery paths, event direction, validation, and incomplete-data behavior.
order: 40
icon: warning
---

Sheetwrite reports every failure your code can see as a `SheetwriteError` with a
stable `code`, so you can branch on it and recover. For committed transaction
sources and framework readiness events, see
[Event direction](/docs/reference/events/#event-direction).

## Stable failure envelope

Every consumer-visible failure of Sheetwrite is a `SheetwriteError`: bad
input, a limit that is passed, and failures of initialization, datasources,
the renderer, export, persistence, snapshots, synchronization, collaboration,
CSV and XLSX. Use `code` and `operation` for control flow; `message` is
diagnostic text and may become more specific. `context` contains
serialization-safe identifiers and numbers, `retryable` is present only when
Sheetwrite can determine it, and `cause` retains the original exception in the
current realm. `toJSON()` omits `cause`. A plain `Error` means a programmer
error, in Sheetwrite or in the calling code.

A failure stays small, whatever data the operation held. The message is cut
to 8 KiB of UTF-8, and so is the sum of the strings in `context`; a cut keeps
the start and the end of the text. A `context` with more than 1,024 entries,
more than 256 entries in one object or array, or more than 32 levels becomes
`{ truncated: true }`.

```ts prelude="wasm" partial="requires application-specific WASM URLs" title="Initialization recovery"
import { createGrid, type Grid, isSheetwriteError, type Workbook } from "@sheetwrite/core";
declare const host: HTMLElement;
declare const workbook: Workbook;
declare const wasmUrl: URL;
declare const correctedWasmUrl: URL;
declare function showInitializationError(message: string): void;

let grid: Grid;
try {
  grid = await createGrid(host, { workbook, engine: { source: wasmUrl } });
} catch (error) {
  if (!isSheetwriteError(error) || error.code !== "initialization-failed") throw error;
  showInitializationError(error.message);
  // The element is as it was, so you can start again with the right address.
  grid = await createGrid(host, { workbook, engine: { source: correctedWasmUrl } });
}
```

The guard checks the shape only: a string `name` and `message`, a non-empty
string `code` and `operation`, and a JSON-safe `context` when present. It
accepts cross-realm errors and serialized envelopes, and it does not compare
`code` with a list, so a code from a newer release passes. Give a `switch` on
`error.code` a `default` branch. A serialized envelope is only a plain object; code
that needs a real `Error` (for `instanceof` or a stack) should create or receive a
`SheetwriteError`.

```ts prelude="wasm" partial="requires surrounding host state" title="Operational recovery"
declare function showRowsNotLoaded(message: string, tryAgain: () => void): void;
declare function reportDegradedRendering(code: string): void;
declare function promptToEnableXlsx(): void;

grid.on("datasource-error", ({ error, retryInMs }) => {
  // Until then, the grid asks again by itself.
  if (retryInMs === null) {
    showRowsNotLoaded(error.message, () => grid.refresh());
  }
});

grid.on("renderer-fallback", ({ error }) => {
  reportDegradedRendering(error.code);
  // Canvas rendering is already active; do not remount the Grid.
});

grid.on("export-error", ({ error }) => {
  if (error.code === "optional-backend-unavailable") {
    promptToEnableXlsx();
  }
});
```

The startup callbacks of the framework components and the grid's error events carry the same
error classes that `@sheetwrite/core` and `@sheetwrite/core/adapter` export.
An edit refused by validation or protection, or because it needs
[cells that are still loading](/docs/features/data/datasources/#editing-cells-that-are-still-loading),
is still a `mutation-rejected` result or event, and
a query over pages that have not loaded still returns its own incomplete result;
neither becomes a thrown error.

## Message ids

A message Sheetwrite writes has a stable `messageId`, such as
`"addon-listed-twice"`, that names the exact failure where `code` names its
category; `toJSON()` includes it. The [errors
reference](/docs/reference/errors/) lists every id with its English text.
Branch on `code`; use `messageId` to tell failures apart in logs or to show
your own text for one of them, since an id stays the same when its text is
reworded. A message your code supplies as text, such as the message of a
`PersistenceError` your adapter throws, has no id.

## Typed error index

Start with [`SheetwriteError`](/docs/api/core/sheetwrite-error/) and
[`isSheetwriteError`](/docs/api/core/is-sheetwrite-error/). Branch on the stable
`code` and `operation` fields; use the boundary-specific classes below only when
their structured fields are needed.

The complete enums are [`SheetwriteErrorCode`](/docs/api/core/sheetwrite-error-code/)
and [`SheetwriteErrorOperation`](/docs/api/core/sheetwrite-error-operation/).
[`SHEETWRITE_ERROR_CODES`](/docs/api/core/sheetwrite-error-codes/) and
[`SHEETWRITE_ERROR_OPERATIONS`](/docs/api/core/sheetwrite-error-operations/)
list the same values at run time; Sheetwrite does not read them, so a bundle
that does not import them does not contain them.

A bad argument from your code that has no error class of its own has the code `invalid-argument`:
simple columns (`create-grid`), row bridge options and row IDs
(`row-bridge`), a custom `CellRenderer.dom()` result (`render`) and store options
(`store`). A sheet ID that no sheet has is `not-found` with operation `store` and `context.sheet`. A limit
override that is not a valid number is `invalid-limits` for transactions,
snapshots, synchronization and IndexedDB loads.

<div class="error-catalog">
<a href="/docs/api/core/snapshot-validation-error/"><code>SnapshotValidationError</code><span>Malformed workbook snapshot; inspect path-qualified <code>errors</code>.</span></a>
<a href="/docs/api/core/snapshot-resource-error/"><code>SnapshotResourceError</code><span>Workbook construction exceeded a configured resource ceiling.</span></a>
<a href="/docs/api/core/incomplete-data-error/"><code>IncompleteDataError</code><span>A query needs datasource pages that are not loaded yet.</span></a>
<a href="/docs/api/core/xlsx-resource-error/"><code>XlsxResourceError</code><span>XLSX import or export exceeded a codec resource ceiling.</span></a>
<a href="/docs/api/core/persistence-error/"><code>PersistenceError</code><span>Host load, commit, or recovery failed with a stable persistence code.</span></a>
<a href="/docs/api/core-browser/indexed-db-pending-commit-storage-error/"><code>IndexedDbPendingCommitStorageError</code><span>Browser durable-queue storage is unavailable, blocked, aborted, corrupt, or over quota.</span></a>
<a href="/docs/api/core-sync/sync-protocol-error/"><code>SyncProtocolError</code><span>Remote synchronization input is malformed or exceeds a protocol bound.</span></a>
<a href="/docs/api/core-sync/sync-pending-capacity-error/"><code>SyncPendingCapacityError</code><span>The durable local queue cannot reserve capacity for another transaction.</span></a>
</div>

## Recovery by boundary

Each error asks for one kind of fix:

| Error | What to do |
| --- | --- |
| `SnapshotValidationError` | Fix the input. It rejects a malformed workbook before any of it loads: inspect its `errors`, each with the path to the bad field, and fix or reject the source instead of retrying unchanged bytes. |
| `SyncProtocolError` | Fix the input. It rejects malformed or resource-violating remote input: fix the producer, and do not replay the same payload. |
| `SnapshotResourceError` | Reduce the document, or raise the limit it names, which you control. It reports a workbook too large to build within the limits. |
| `XlsxResourceError` | Reduce the input or output, or explicitly change the applicable limit. It keeps `resource`, `limit` and `actual`. |
| `resource-limit` from `csv-import` | Split the file, or raise the limit that `context.resource` names. `context.at` is the cell where the file passed it. |
| `IncompleteDataError` | Load the datasource pages it names, or use a visible-window operation. Do not treat unloaded cells as empty. |
| `SyncPendingCapacityError` | Drain or reconcile pending work, then retry. It rejects a new local transaction before it can exceed the durable queue ceiling. |
| `PersistenceError` | Read its `cause` and code. It keeps the `cause` your load or commit code threw, and its code tells aborted work, invalid snapshots, resource limits, missing state and rejected commits apart. |
| `IndexedDbPendingCommitStorageError` | Read its code: browser storage that is unavailable, blocked, aborted, corrupt or out of quota. |
| A worker failure | Nothing to fix: the grid keeps working on the canvas renderer and emits `renderer-fallback`, as described below. |

Worker failures switch to the canvas renderer and emit `renderer-fallback`. Call `grid.rendererKind()` to report the active renderer, not the requested option. `error.context.failure` tells why the worker stopped:

| `failure` | Meaning |
| --- | --- |
| `spawn` | The script did not load or start. |
| `crash` | An uncaught error after start. |
| `protocol` | A message that one side cannot read, for example a `workerUrl` copy from another release. |
| `timeout` | No `ready` reply in 10 seconds. |
| `fatal` | The worker lost its 2D context. |

The worker requests do not return promises, so no request stays pending after a failure or `destroy()`.

## Engine failure

An internal mistake can stop the engine, for example with
`RuntimeError: unreachable`. Its memory can then hold half a change, so
Sheetwrite never calls that engine again.

**A grid that can be edited restarts by itself.** It keeps the document outside
the engine: a copy from soon after the start, and every finished change since.
From these a new engine makes the workbook again.

- Every finished change is there, saved or not. The selection stays.
- The change that was being made isn't there. A message names it, for example “12.5” in B3 or Clear in A1:A4, and offers to copy a lost text.
- If a finished change can't be made again, that change and all after it are left out. The message says so, and `engine-restarted` gives them as `notMade`.
- Undo starts anew.

A read-only grid has nothing to lose, so it doesn't keep a copy. It shows its
last picture and a message that asks to reload the page. An editable grid does
the same when its workbook can't be made again, and then offers to copy what was
typed since the copy.

In your code:

- The call that stopped the engine throws a `SheetwriteError` with code `engine-failed` and operation `engine`. Its `cause` is the trap.
- Every grid on that engine emits `engine-failed`, with the unfinished change as `change`. Until the restart is done, it is read-only, and its store answers like a sheet whose rows are still loading. `exportSnapshot()` throws `engine-failed`, so nobody saves a workbook without its cells. If you read cells to save them, ask `store.queryCapability(sheet)` first: while it says `incomplete`, a missing cell reads as `#GETTING_DATA`.
- An error that one of your listeners throws doesn't hold up the restart. It reaches `window.onerror` like any other.
- A stop is always a mistake in Sheetwrite, never in your app. Please report it on GitHub with the text of `event.error.cause`, which names the place in the engine.
- A store without a grid throws `engine-failed` from `applyTransaction`, `recalculateVolatile` and `loadPage`. You can make a new store or grid at once.

One grid can also stop alone, when an edit is refused and Sheetwrite can't take
back the part it already applied. That grid restarts in the same way, and other
grids go on. Neither the refused edit nor any part of it was sent to your data
source or to other people.

To do all of this yourself, call `preventDefault()`. Then destroy the grid and
create a new one from a document that you saved, not from the failed grid or
store. The new engine uses the same compiled module and downloads nothing.
[`sync.pendingCommits()`](/docs/features/collaboration/#durable-pending-commits)
still returns the edits that weren't sent.

```ts prelude="wasm" partial="requires surrounding host state" title="Restart from your own document"
import { createGrid, type Grid, type WorkbookSnapshot } from "@sheetwrite/core";
declare const host: HTMLElement;
declare function lastSavedSnapshot(): Promise<WorkbookSnapshot>;
declare function useGrid(next: Grid): void;
declare function reportEngineFailure(code: string): void;

grid.on("engine-failed", async (event) => {
  event.preventDefault();
  reportEngineFailure(event.error.code);
  grid.destroy();
  useGrid(await createGrid(host, { snapshot: await lastSavedSnapshot() }));
});
```

- [`GridEvents`](/docs/api/core/grid-events/)
- [`SnapshotValidationError`](/docs/api/core/snapshot-validation-error/)
- [`IncompleteDataError`](/docs/api/core/incomplete-data-error/)
- [`SheetwriteError`](/docs/api/core/sheetwrite-error/)
- [`isSheetwriteError`](/docs/api/core/is-sheetwrite-error/)
- [Framework lifecycle](/docs/frameworks/lifecycle/)
