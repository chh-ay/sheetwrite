---
title: Persistence and recovery
description: Save workbooks as versioned snapshots, keep unsaved edits through reloads and offline, and know what is saved with the document and what is not.
menu: Persistence
order: 60
icon: save
---

```ts prelude="collaboration" partial="requires a persistence adapter" title="Load, mount, and queue"
const response = await fetch("/documents/products");
const saved = (await response.json()) as WorkbookSnapshot;

const grid = await createGrid(host, { snapshot: saved });
const sync = new SyncCoordinator(grid, adapter, {
  documentId: "products",
  serverVersion: saved.version ?? 0,
});

saveButton.onclick = () => void sync.sendNext();
```

<div class="sw-grid-result" data-caption="Result: restored Products snapshot, with no local edits queued">

| Notebook | 3 | 8 | **$24.00** |
| --- | --- | --- | --- |
| Pen | 5 | 2 | **$10.00** |

</div>

| Snapshot / session state | Immediately after opening this example |
| --- | --- |
| Loaded document | `products`, version `7` (the example response's `version`) |
| Restored cells | A1:C2 contain the product inputs shown above. D1 and D2 retain `=B1*C1` and `=B2*C2`, with bold currency formatting. |
| Outgoing queue | Empty: loading the snapshot creates no change event or undo entry. |
| Next local edit | Queued until your code calls `sync.sendNext()`, here through the Save button. |

This preview assumes `/documents/products` returns a valid snapshot at version `7` containing those cells and styles. It is not a built-in endpoint or a save acknowledgement: mounting a snapshot does not prove that a later edit has been persisted.

**Try it live:** [Database showcase](/showcases/collaboration/#database) — edit cells, hold commits, and reload to inspect recovery. The showcase uses IndexedDB in your browser, not your server.

**Full setup:** use the element and setup from [Your first grid](/docs/start/first-grid/), then the [complete HTTP adapter and load/mount flow](/docs/features/collaboration/#load-mount-queue-and-acknowledge). You supply `adapter`, the document endpoint, and `saveButton`; `serverVersion` must come from the loaded snapshot.

Sheetwrite defines how saving works; you supply the database and the endpoint. A `PersistenceAdapter` loads a `WorkbookSnapshot`, which carries its schema version, and saves `PendingCommit` records, which never change once made and carry a stable `clientMutationId` and a `baseVersion`.

## What your app implements

| Part | You provide | Sheetwrite provides |
| --- | --- | --- |
| Load | `PersistenceAdapter.load` returns a validated `WorkbookSnapshot` with its `version`. | `createGrid` with `snapshot`, `validateWorkbookSnapshot` |
| Save | `PersistenceAdapter.commit` appends one version in one database transaction. | `SyncCoordinator` queues, sends, and acknowledges commits in order. |
| Large undo | `restoreBlock` in your operation handler. Optional: `PersistenceAdapter.commitBatch`. | The Grid encodes large restores and, if needed, splits them into atomic batches. |
| Offline work | Nothing, in the browser. | `IndexedDbPendingCommitStorage` keeps pending commits across reloads. |
| Conflicts | A recovery UX for conflicts that rebase cannot resolve. | Conservative rebase and typed conflict events. |

The [collaboration guide](/docs/features/collaboration/#load-mount-queue-and-acknowledge) has a complete HTTP adapter, the server table design, and the commit steps.

A commit response is `applied`, `duplicate`, or `conflict`. Applied and duplicate acknowledgements advance the server version. A conflict may provide ordered operations since the base or a current snapshot. When two edits to structure or formulas conflict in a way Sheetwrite cannot settle, your app asks the user rather than merging silently.

`IndexedDbPendingCommitStorage` from `@sheetwrite/core/browser` keeps edits that are not yet saved on the server across page reloads. Its typed errors report blocked upgrades, unsupported schemas, a full quota, and failed or aborted transactions. Without a storage for pending edits, Sheetwrite keeps them in memory only.

## Serializable documents

Use `WorkbookSnapshot` plus `validateWorkbookSnapshot()` at persistence boundaries. A snapshot with another `schemaVersion` than today's `2` is refused with a structured error. Sheetwrite 0.8 and older wrote `1`: save such a workbook as an XLSX file there, and [open that file](/docs/import-export/xlsx-import/). `DocumentOp` is the exhaustive reducer operation union, including metadata and sheet lifecycle operations.

Whatever `exportSnapshot()` gave opens again. `createGrid` checks the snapshot itself and has no size limit of its own; it refuses a document only when the memory has no room for it. `validateWorkbookSnapshot()` does have [size limits](/docs/reference/compatibility-limits/#transactions-and-snapshots), because it also checks data from people you don't know. So don't put it before `createGrid` for your own documents.

**Large documents:** Chrome and Node can't hold a text of more than 512 MiB, so `JSON.stringify(grid.exportSnapshot())` throws from about 7,000,000 filled cells on. A cell takes about 77 bytes of JSON, more with long text or a format. Count the cells before you save, and warn in time:

```ts prelude="core" partial="continues with a grid" title="How many cells a snapshot has"
const snapshot = grid.exportSnapshot();
const cells = snapshot.sheets
  .flatMap((sheet) => sheet.cells)
  .reduce((total, block) => total + block.cells.length, 0);
```

Above that, store the snapshot without `JSON.stringify`, for example as an object in IndexedDB, or one sheet at a time.

Opening needs the most memory, and the page waits until it's done. In our test with Bun, the page's process took 1 GB for 4,000,000 numbers and 2 GB for 8,000,000, with the snapshot in it. Formulas and long texts take more. A browser gives one page only a few gigabytes on many computers, so split documents above that size into several workbooks.

| Call | Behavior |
| --- | --- |
| `await createGrid(host, { snapshot, ...settings })` | Checks and loads every sheet before the grid appears. Loading emits no change event or undo entry. |
| `grid.exportSnapshot()` | Reads each sheet in bulk and returns its non-empty cells in blocks, the same blocks for the same workbook every time. |
| `grid.applyRemoteOperations(operations)` | Emits a change with `source: "remote"`. It stays outside local undo history and outside `SyncCoordinator`'s outgoing queue. |
| `new SyncCoordinator(grid, adapter, options)` | Queues each non-empty local transaction as an immutable mutation record. Its `serverVersion` option is required and should come from the loaded snapshot. |
| `sync.sendNext()` / `sync.retry(id)` | Sends when your code decides. A retry keeps the original ID. |
| `sync.subscribe(source)` | Accepts a transport-neutral callback source and validates strict version order. |

Loading a snapshot, pasting or writing a block of cells, and loading pages from a datasource with the default dense storage write plain values (numbers, text, `TRUE`/`FALSE` and blanks) one column at a time. A page of 100,000 × 10 such cells writes in about a third of the time a cell-by-cell write takes. Snapshot loads and pastes gain less, because most of their time goes to encoding text in JavaScript. Writes that include formulas or cell references, sheets that show spilled formula results, and datasources with `datasourceStorage.mode: "paged"` write one cell at a time. On a paged datasource, a page that arrives later never overwrites cells you edited, and an edit that would go over `dirtyCellLimit` is rejected without writing any of its cells.

`MemoryPersistenceAdapter` is a working example of a server that orders edits, for tests and reference; it does not store anything durably. Adapter methods accept `AbortSignal`. Transport failures use `PersistenceError`, while version conflicts are typed commit responses that keep local work.

### What a snapshot saves, and what it does not

A snapshot saves the workbook: its sheets and data, formulas, formatting, validation, protected ranges, notes, names, filters and the like.

It never saves what belongs to one user's view of the grid: the selection, scroll position, text cursor, search highlights and other temporary highlights, the read-only setting your app chose, the local zoom, and grid options such as `renderer` and `readOnly`.

## Opt-in version archives

Import `HistoryArchive` and `MemoryHistoryStorage` from `@sheetwrite/core/history`.
For durable browser storage, import `IndexedDbHistoryStorage` from
`@sheetwrite/core/browser/history`. Neither entrypoint is loaded by a normal grid.
The archive is a headless storage module. It does not add grid commands.

Open an archive with a stable `documentId` and storage adapter. Call `initialize`
once with a fully loaded, committed `WorkbookSnapshot` and its creation time.
On restart, `HistoryArchive.open` reads only the durable recorder cursor.

Pass each **committed**, ordered transaction to `record`. A `CommittedTransaction` carries
`baseRevision`, `revision`, `mutationId`, `authorId`, `time`, and `operations`.
Do not record optimistic grid change events. The document authority must confirm
the revision and author first. `HistoryArchive` implements `CommitJournal`, so the
reference `MemoryPersistenceAdapter.recordHistory` can record each commit as part of
it; see [Authors and version history](/docs/features/collaboration/#authors-and-version-history)
for the server contract. This module does not replace `SyncCoordinator` or the
durable pending queue.

The second argument to `record` is a snapshot provider. It runs only when a
checkpoint is due. It must return the complete committed document at the incoming
revision, including matching `documentId` and `version`. A grid snapshot still
needs its confirmed persistence revision attached by the host.

| Archive call | Behavior |
| --- | --- |
| `initialize(snapshot, time, signal?)` | Atomically publish the initial checkpoint. |
| `record(commit, captureSnapshot?, signal?)` | Append one confirmed transaction; create a checkpoint and automatic marker when due. |
| `saveVersion(name, authorId, time, signal?)` | Name the durable head without copying the workbook. Flush pending edits before calling it. |
| `listVersions({ maxEntries?, maxBytes?, cursor?, signal? })` | Read bounded metadata, newest first. A new publication invalidates an old cursor. |
| `readVersion(id, signal?)` | Rebuild the document of one version. When the version has log entries after its checkpoint, replay runs in a separate engine instance, so the document engine's memory does not grow. Starting that instance reuses the compiled module. The archive keeps that rebuilt version, so a compare and a restore of the same version that follow do not rebuild it again. |
| `diffVersions({ from, to, cursor?, maxEntries?, signal?, kernel? })` | One page of the changes between two versions; see [Compare versions](#compare-versions). |
| `prune({ beforeTime?, targetBytes?, signal? })` | Remove eligible automatic markers and unreachable records. Keep named markers. |
| `deleteVersion(id, signal?)` | Explicitly remove one marker. Keep chunks another version or reader still needs. |
| `storageUsage(signal?)` | Read retained encoded bytes and record/marker counts. This is not a JS heap estimate. |
| `releaseMemory()` | Free the one rebuilt version the archive keeps between `readVersion`, `restoreVersion` and `diffVersions`. The version history panel calls it when it closes and when its grid trims memory. A moved head is never reused. |

### Chunks and limits

Checkpoints contain references to per-sheet records, fixed **16-row by 4-column**
cell pages, and separate metadata blocks. Large metadata arrays use 128-entry
blocks. Content IDs include the schema, encoding, references, and compressed
payload. Unchanged pages are shared across checkpoints. SHA-256 verification and
bounded inflate run before replay.

An automatic marker is made after five active minutes with committed edits. Each
marker keeps the checkpoints made since the marker before it, so the log between two
retained versions stays readable for a diff.
A checkpoint is due after 30 active minutes, 1,000 transactions, or 2 MiB of log.
No history timer or workbook-sized version cache runs in the background.

The defaults are a 64 MiB encoded snapshot ceiling, 1 MiB decoded log segments,
64 MiB per atomic transaction, a 256 MiB working-set reservation, and 512 MiB
retained storage per document. Snapshot capture uses a conservative reservation
in addition to its encoded limit, so a large snapshot can reach the working-set
limit first. Metadata pages contain at most 100 entries or 256 KiB. An atomic
transaction can cross log segments, but replay never exposes a partial transaction.

Automatic markers have a 30-day age ceiling and can expire earlier to meet the
storage cap. Up to 100 named markers stay pinned until explicitly deleted.
Pinned data or the current head exceeding capacity makes archiving fail; it does
not delete named versions or discard pending document edits. The host can override
storage, cadence, and retention limits through `HistoryArchiveOptions.limits`.

### Implement a history storage adapter

`HistoryStorageAdapter` has four asynchronous methods: `put`, `get`, `list`, and
`prune`. Every request includes document identity, resolved ceilings, and an
optional `AbortSignal`.

- `put` publishes immutable chunk records, a head, and an optional marker in one
  transaction. Compare `expectedGeneration` before any publication. Dependencies
  precede their owners. A reader can also acquire or release a short-lived pin.
- `get` returns a manifest, marker, or bounded payload. A pinned record read
  renews its five-minute lease. Expired leases fail rather than read pruned data.
- `list` returns bounded marker metadata, filtered by revision interval, or
  metadata for a selected record kind. It never returns cell payloads.
- `prune` compares the expected generation, removes eligible markers, and deletes
  records only when no head, marker, record, or active reader refers to them.

Keep document commit and history journaling in one host database transaction or
a durable transactional outbox when collaboration is connected. An in-page event
listener alone is not a durable journal. The supplied memory adapter is session
storage; the IndexedDB adapter uses atomic database transactions and closes its
database connection after each request.

`HistoryError` extends `SheetwriteError`. Its stable codes distinguish invalid
history, an invalid restore scope, generation conflicts, capacity, missing records,
integrity, unavailable storage, blocked database open, and transaction failures. An abort rejects with
the caller's `signal.reason`. It never publishes a partial marker.

### Restore a version

`archive.restoreVersion(grid, versionId, scope, { sync, signal, kernel })` brings back part or
all of a version on a live grid as **one undoable change**: one undo step, one `change`
event with `commitReason: "restore"`, and, with `sync`, one synchronized transaction.
The version is rebuilt in a separate engine instance, or taken from the archive when
`readVersion` or a restore just rebuilt it. Sheet and workbook settings are
compared and only the changed ones are written. The cells of the scope are compared
with the version's by position, and only the rows whose sources or styles differ are
cleared and written again. When a sheet changes size or columns, or the restore adds,
removes or renames sheets or changes tables, pivots or the data model, every cell of
the scope is cleared and written again from the version. All of it uses ordinary
document operations, so the undo step and the synchronized transaction grow with the
rows that are written. The comparison runs on the history kernel; `kernel` sets where
its WASM comes from, as in `diffVersions`.

In a shared document whose `SyncCoordinator` is at the archive head (its server version
is the head's revision), the grid holds the head. The restore then reads only the
checkpoint pages where the version and the head differ, or that their log tails write,
and writes those cells again; it does not rebuild the whole version. It rebuilds the
version whole when a log tail holds operations other than cell writes, styles, clears,
notes, row metadata, sheet settings and sheet order, when a sheet is added, removed or
reshaped, or when more than a quarter of the version's pages differ.

| Scope | Restores | Keeps current |
| --- | --- | --- |
| `{ kind: "workbook" }` | Every sheet (re-creating removed sheets with their IDs and removing later ones), sheet order, names, the data model (table relationships and measures), saved queries, the saved values of linked workbooks, calculation options | Retained OOXML parts (`xlsxSource`), as undo does |
| `{ kind: "sheet", sheet }` | That sheet's name, size, columns, cells, styles, notes, merges, rules, hyperlinks, protected ranges, row metadata, frozen panes, tables, charts and pivots; a removed sheet comes back with its ID | Other sheets, workbook names |
| `{ kind: "range", range }` | Values, formulas, styles, notes, and merged cells and hyperlinks inside the range | Sheet size, rules, tables, charts, pivots, everything outside the range |

A sheet keeps its ID, so formulas on other sheets keep their references. When a
sheet was smaller in the version, its last rows or columns are deleted: as with a
manual delete, a reference into those rows becomes `#REF!`, and undoing the restore
brings the rows and the references back. A range restore rejects with `invalid-scope`
when the range cuts a merged cell or hyperlink, now or in the version; the message
names the object's rows and columns, so the user can widen the range.

In a shared document, pass the grid's `SyncCoordinator`. The restore needs it online
with no pending or conflicted commits, and rejects with `conflict` if the document
changes while the version is read. A restore commit is never rebased; see
[Restoring versions](/docs/features/collaboration/#restoring-versions).

### Compare versions

`archive.diffVersions({ from, to })` returns one page of the changes from an earlier
version to a later one. Both versions are rebuilt in private engine instances and
compared in windows of at most 65,536 cells by a small, history-only WASM kernel
(`@sheetwrite/wasm/history`, about 28 KB gzip). The kernel has no formula engine. It
loads the first time a diff runs, so a grid that never compares versions downloads
nothing for it. Pass `kernel` to load its WASM from a URL your bundler emitted for
`@sheetwrite/wasm/history.wasm`.

Checkpoint cell pages are content-addressed, so the compare reads only the pages
that can differ. A page of the later version is skipped when all its cells meet,
through the log's row and column alignment, one page of the earlier version with the
same content ID, and neither version's log tail writes them. The other pages, and the
pages their cells meet, are rebuilt; the rest of each version stays empty. The result
is the same as rebuilding both versions whole. Both versions are rebuilt whole when a
version's log tail holds an operation other than cell writes, styles, clears, notes,
row metadata, sheet settings and sheet order, or when more than a quarter of the pages
would be read. A changed cell that holds a formula or a reference takes its calculated
value from the whole version. A small change of a large workbook reads a few pages
instead of all of them.

| Page field | Contents |
| --- | --- |
| `cells` | Changed cells as typed columns: `sheet` (index into `sheetIds`), `row`, `col`, `beforeRow`, `beforeCol`, `flags` and `author` (index into `authors`). |
| `details` | Before and after of each changed cell (value, formula source, style) and every person who wrote it between the versions. |
| `lines` | Rows and columns that were added, removed or moved, with the sheet, the position, how many, and who did it. The same on every page. |
| `removedCells`, `removedDetails` | The filled and formatted cells of removed rows and columns, with their positions in the earlier version, and what each one held. |
| `sheets` | Sheets that were added, removed, or changed outside their cells, with the changed fields (for example `name`, `rowCount` or `merges`) and the last person who changed them. |
| `workbook` | Workbook fields that changed, such as `namedRanges` or `calculation`. |
| `cursor` | Present when more changes follow. Pass it back to read the next page. |

`flags` combines the `HistoryDiffFlag` bits `value`, `formula`, `style`, `added` and
`removed`. Sources are compared, not calculated values: a formula whose result changed
but whose source did not is not a change. Styles are compared by content.

Rows and columns are aligned through the structural operations of the log, so an
inserted, removed or moved row does not make the rows below it changed. `beforeRow` and
`beforeCol` give the position of a cell in the earlier version, or `HISTORY_DIFF_NONE`
on a row or column that was added. A removed row or column has no cell in the later
version, so its cells are in `removedCells`, not in `cells`. A sorted range (`permuteRows`) is compared by
position, so its moved cells show as changed, and so are the cells that a cut and paste
(`moveCells`) leaves and lands on, and every cell an Insert or Delete with Shift cells
(`moveCells` with `shift`) moves. Each change names the last person whose
logged write reached the cell; the write follows the cell through inserted and removed
rows. When a change is older than the retained log, or a version between the two was
deleted, `author` is `HISTORY_DIFF_NONE` and `logComplete` is `false`. Rows and columns
are then compared by position before the retained part of the log.

Two versions are equal when `sheets`, `workbook`, `lines`, `cells` and `removedCells` are
all empty and there is no `cursor`. If any part can't be compared, `diffVersions` rejects
with a `HistoryError` whose `code` is `integrity`; it never returns a page without that part.

A page holds at most 1,000 changed and removed cells together (`maxEntries`). A diff keeps nothing between pages:
each request continues from `cursor` and rebuilds the versions that the archive does not
keep (see `releaseMemory`), so a closed or aborted diff holds no memory of its own.

`diffVersions({ from, to: "head" })` compares a version with the committed head. The
head is leased for the call, so a concurrent prune cannot remove its records.

### Version history panel

Install `historyAddon()` from `@sheetwrite/core/history` and give a grid its
archive and author in `createGrid(host, { workbook, addons: { history: { archive, authorId } } })`
to show Review › **Version History** and **Save Version** in the full ribbon, the
compact ribbon and the toolbar. Options given to `historyAddon({ ... })` apply to
every grid, and a grid's settings replace them field by field. The grid's first
paint does not change: the panel loads as a separate chunk on the first command.

```ts compile title="Opt in to the version history commands"
import { createGrid } from "@sheetwrite/core";
import { historyAddon, type HistoryArchive } from "@sheetwrite/core/history";
import "@sheetwrite/core/styles.css";

async function mount(host: HTMLElement, archive: HistoryArchive, authorId: string) {
  return await createGrid(host, {
    engine: { addons: [historyAddon()] },
    workbook: {
      activeSheet: "s1",
      sheets: [{
        id: "s1", name: "Sheet1", rowCount: 10,
        columns: [{ key: "item", header: "Item", width: 120 }],
      }],
    },
    config: { ribbon: true },
    addons: { history: { archive, authorId } },
  });
}
```

The panel lists versions with their author and time and names the committed head
after pending changes are sent. It compares a version with a later version or the
current committed document, page by page, with added (+), removed (−) and changed (≠)
cells, before and after, and authors. It opens a read-only preview, and restores the
workbook, one sheet or a range after a confirmation. Pass `sync` so the panel waits
for pending changes and restores through the coordinator, and `authorName` to show
display names instead of IDs.

## Large undo

Undo of a large clear can be larger than one transaction allows. Sheetwrite sends such a restore as one compressed `restoreBlock` operation, so your server must accept that operation. When even the compressed restore needs more than one server version, the Grid uses an atomic batch, which needs `commitBatch`. Without `commitBatch`, only that undo is rejected; everything else works. See [Large undo and atomic batches](/docs/features/collaboration/#large-undo-and-atomic-batches).

## Edge cases and limits

- A local commit costs the same at any offline queue depth. `SyncCoordinator` does not walk every pending commit to pick a base version or report its state.
- Remote operations never enter the outgoing queue, so they are not sent back.
- A version conflict keeps the local edits; your app decides with the user how to resolve it.

## See also

- [Collaboration and conservative rebase](/docs/features/collaboration/)
- [Events → Sync coordinator events](/docs/reference/events/#sync-coordinator-events)
- [Document operations reference](/docs/reference/document-operations/)
- [`PersistenceAdapter` and sync API](/docs/api/core/persistence-adapter/)
- [`@sheetwrite/core/browser`](/docs/api/core-browser/)
- [Database showcase](/showcases/collaboration/#database): IndexedDB persistence, reload recovery, and compaction, live.
