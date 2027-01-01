---
title: Events
description: Grid events, their payloads, and which events carry committed document changes.
order: 30
icon: live
---

`grid.on(evt, fn)` subscribes to a grid event and returns an `off()` function. Call it to unsubscribe.

```ts prelude="core" partial="requires surrounding host state" title="Observe committed changes"
const off = grid.on("change", ({ transaction, source, commitReason }) => {
  if (source === "local") console.log(commitReason, transaction.patches.length);
});
// later
off();
```

After a user types a value and presses Enter, the log shows `edit-enter 1`.

## Event direction

`change` is the committed transaction stream. `ChangeEvent.source` is `local` for edits by the user or your code, which your app may save, and `remote` for already-persisted input that must not be enqueued again. Selection, search, renderer fallback and other UI events only report; they change nothing to save.

Framework `onGridChange` / `grid-change` callbacks carry the same committed event. The framework components' ready event is `{ grid, generation, reason }`; `reason` is `initial`, `input-reset` or `renderer-reset`. The React ref, Vue exposed grid or Svelte binding is set before the ready event and cleared when the grid is replaced.

## Grid events

An event tells that something changed. What happened before you listen is in the grid's state, so read the state first and then listen, without an `await` in between:

```ts prelude="core" partial="requires a mounted grid" title="Problems of the data, whenever you ask"
const report = (problem: Problem) => console.warn(problem.message, problem.hint);
grid.getLoadProblems().forEach(report);
grid.on("data-problem", report);
```

| Event | The state it changes |
| --- | --- |
| `data-problem` | `grid.getLoadProblems()`: what loading the data found, at most one problem for each column and one for the number of cells. Rows that load later add to it, and loading rows again replaces what was found in them. A cell that a person corrects stays in it, and the places are those at the time of loading, also after rows were inserted above |
| `loading-change` | `grid.isLoading()`: whether the rows the grid shows wait for their data source |
| `renderer-fallback` | `grid.rendererKind()`. The console names the reason |

A data source that fails without another try leaves nothing to read here: your own `getRows` knows it, and `datasource-error` tells it.

All events and what they bring:

| Event | Payload |
| --- | --- |
| `change` | `ChangeEvent`: `{ transaction; changes; commitReason; source: "local" \| "remote"; epoch? }` |
| `selection` | `{ selection: Selection \| null; sheetFocus: CellAddress \| null }`. `selection` is in displayed rows. `sheetFocus` is the active cell in data rows; it names a hidden active cell when `selection` is `null`. |
| `scroll` | `{ scrollTop; firstRow; lastRow; scrollLeft; firstVisibleColumn; lastVisibleColumn }`; the visible-column fields are `number \| null`. |
| `edit-begin` | `{ addr: CellAddress; sheetAddress: CellAddress }`: `addr` in displayed rows, `sheetAddress` in data rows. |
| `edit-commit` | `{ addr: CellAddress; sheetAddress: CellAddress; value: CellValue }` |
| `cell-mode` | `{ mode: CellMode }`: `ready`, `enter`, `edit` or `point`, when Excel's cell mode changes. `grid.getCellMode()` reads it. See [Inline editing](/docs/features/grid/editing-and-clipboard/#inline-editing). |
| `search` | `SearchResult`: `{ query: string; matches: CellAddress[]; active: number }` |
| `command-state-change` | `{ states }`: every command's `GridCommandState`. See [Command state for your own controls](/docs/features/grid/toolbar-and-ribbon/#command-state-for-your-own-controls). |
| `mutation-rejected` | `{ issues: MutationIssue[] }` |
| `active-sheet` | `{ sheet: SheetId }`, after the visible sheet changes (direct call or cross-sheet scroll). |
| `history-step` | `{ direction: "undo" \| "redo"; step: string; range: Range \| null; shortened: boolean; spared: number }`, after an undo or redo. `step` names it, such as "Paste"; `range` is the changed cells in data rows, or `null`. `shortened` is `true` when someone else deleted cells of the step. `spared` is the number of cells that it left alone, because someone else has changed them since. |
| `hyperlink-activate` | `HyperlinkActivationEvent`: `{ address; hyperlink; target; defaultPrevented; preventDefault() }`, before the grid follows a link. `preventDefault()` keeps it from opening or going to `target`. |
| `theme-change` | `{ theme: Theme }`, after `setTheme` or `replaceTheme` changes the base theme. |
| `renderer-fallback` | `{ requested: "worker"; error: SheetwriteError }`, once, when the worker renderer could not start or stopped. `error.context.failure` is `spawn`, `crash`, `protocol`, `timeout` or `fatal`. |
| `datasource-error` | `{ request; error: SheetwriteError; retryInMs: number \| null }`; `request` is the `DataSourceRequest` without its `signal`. `retryInMs` is the pause before the grid asks again, or `null` when it does not; see [When a request fails](/docs/features/data/datasources/#when-a-request-fails). `error.context` holds the request numbers, `columnBandCount` and the `start` and `end` of the first 64 column bands; read the column keys from `request`. |
| `data-problem` | `Problem`: a `number`, `currency` or `date` column of your data has a text that doesn't fit, such as `59,00`, and the cell keeps it as text. Once for each column; `at` and `places` name the cells, `message` has an example and `hint` says what to pass. The console gets a warning too. The code `above-cell-limit` says instead that the opened workbook has more filled cells than edits may reach, so edits that add cells are refused |
| `loading-change` | `{ sheet: SheetId; waiting: boolean }`, when the rows the grid shows start or stop waiting on `DataSource.getRows`; once per change. `sheet` is the sheet whose rows were awaited. Adapters: React `onLoadingChange`, Vue `@loading-change`, Svelte `onLoadingChange`. See [Loading states](/docs/frameworks/lifecycle/#react-to-loading). |
| `export-error` | `{ format: "csv" \| "xlsx"; error: SheetwriteError }`, when a built-in toolbar or context-menu export fails. |
| `chart-select` | `ChartRef \| null`, when a chart on the active sheet is selected; `null` when no chart is selected. |
| `picture-select` | `PictureRef \| null`, when a picture on the active sheet is selected; `null` when no picture is selected. |
| `chart-activate` | `ChartRef`, when the user presses Enter on a selected chart, for example to open its editor. |
| `engine-failed` | `{ error, change, defaultPrevented, preventDefault() }`, when the engine stopped after an internal mistake, or when an edit of this grid could be neither applied nor taken back. An editable grid then restarts by itself, unless you call `preventDefault()`; see [Engine failure](/docs/concepts/error-handling/#engine-failure). |
| `engine-restarted` | `{ notMade: readonly Transaction[] }`, after such a restart. `notMade` holds the finished changes that the workbook doesn't have because one of them can't be made again; mostly it's empty. |
| `engine-family-error` | `{ families: readonly EngineFamily[]; error: SheetwriteError }`, once per outage, when [functions that load on demand](/docs/start/engine-families/#while-a-family-loads) can't be loaded after a few tries. `error.cause` tells why. The formulas calculate by themselves once the families arrive. |
| `key-bindings-change` | `{ bindings: KeyBindings }`, after each change in the Keyboard shortcuts panel. `bindings` holds every action whose keys differ from Excel's defaults (`{}` after Reset all); store it and pass it back as `config.keyboard.bindings`. |
| `custom-lists-change` | `{ lists: string[][] }`, after the user adds, edits or deletes a list in the Sort dialog's Custom Lists. `lists` holds every list of the user's, without Excel's built-in ones; store it and pass it back as `config.customLists`. |

`commitReason` is one of `edit-blur`, `edit-enter`, `edit-tab`, `edit-programmatic`, `paste`, `clear`, `fill`, `structure`, `style`, `replace`, `sort`, `restore`, `undo`, `redo` or `api`. The type still lists `cut`, but no commit has it: a cut changes nothing, and its paste commits as `paste`.

## Sync coordinator events

`SyncCoordinator` has its own event stream. `sync.on(fn)` returns an unsubscribe function:

```ts prelude="collaboration" partial="requires surrounding host state" title="Sync events"
const sync = new SyncCoordinator(grid, adapter, {
  documentId: "products",
  serverVersion: loadedSnapshot.version ?? 0,
});
const off = sync.on((event) => {
  if (event.type === "conflict") showConflict(event.response);
  if (event.type === "reload-required") requestFreshSnapshot();
});

saveButton.onclick = () => void sync.sendNext();
// later
off();
sync.destroy();
```

| `event.type` | Payload |
| --- | --- |
| `state` | `state` |
| `restored` | `pending` |
| `persisting`, `pending`, `sending` | `mutation` |
| `acknowledged` | `clientMutationId`, `version`, `duplicate` |
| `conflict` | `mutation`, `response` |
| `remote-applied` | `operation` |
| `reload-required` | `expectedVersion`, `receivedVersion`, optional `snapshot` |
| `reloaded`, `recovered` | `serverVersion`, `pending` |
| `storage-error`, `error` | `error`, optional `clientMutationId` |

## Edge cases and limits

- Persist only `change` events with `source: "local"`. Remote input is observable but never belongs in outgoing local persistence.
- `changes` is empty for commits that only change metadata.
- Some operations add their cells to `changes` only while detailed change capture is on: packed writes (`setBlock`, `restoreBlock`), content clears (`clearRange`), cell moves (`moveCells`), row and column moves (`moveRows`, `moveColumns`) and row permutations (`permuteRows`). With capture off they add nothing, and `transaction.patches` still holds them. `set` and `setRange` always add their cells. In a transaction that mixes operations, each operation follows its own rule.
- Undo and redo follow the operations they replay. Paste is not one operation: a rectangular paste writes `setBlock`, and a sparse paste can write `setRange`.
- Capture is on when the grid has a row bridge: the `Sheetwrite` component with `getRowId`, or `SheetwriteGrid` with `rowBridge`. Without a bridge it is off, for every component and for `createGrid`. Call `grid.store.setDetailedChangeCapture(true)` to turn it on. It is off by default because it reads each cell before the write.
- Loading a snapshot and loading data source pages emit no change event.

## See also

- [Grid methods](/docs/features/grid/grid-methods/#lifecycle)
- [Persistence](/docs/features/data/persistence/)
- [Error handling](/docs/concepts/error-handling/)
- API reference: [`GridEvents`](/docs/api/core/grid-events/), [`ChangeEvent`](/docs/api/core/change-event/) and [`SyncCoordinatorEvent`](/docs/api/core-sync/sync-coordinator-event/)
