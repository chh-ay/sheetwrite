---
title: Documents and operations
description: What a workbook snapshot holds, how document operations change it, how a transaction is applied, and the shapes a cell value can take.
---

A Sheetwrite workbook is plain data: a snapshot you can save, and operations
that change it. This page explains what a snapshot holds, how edits travel as
operations, and how they reach your server.

## Document protocol and storage transactions

`WorkbookSnapshot` is the document: plain JSON with a schema version. Schema 1
holds the sheets, their order and IDs, stable column keys, what each cell holds
(a value, a formula or a reference), the styles of cells that have one, row
heights, merges, frozen panes, conditional
formats, validation rules, protected ranges, notes, hyperlinks, row groups,
hidden sheets and rows, filters, sort keys, tables, charts, PivotTables and
named ranges. Workbook calculation settings, the data model, saved queries,
external links and the parts of an XLSX file Sheetwrite keeps without reading also travel with the
snapshot when present. The formula is what counts: calculated values are
worked out again on load and are not saved.

`DocumentOp` is the exhaustive plain-data mutation vocabulary for that document.
Cells, ranges, rows/columns, merges, row metadata, frozen panes, conditional
formats, validation, protection, notes, hyperlinks, row groups, named ranges,
tables, charts, PivotTables, the data model, saved queries, external links,
workbook calculation settings, and sheet lifecycle operations use the same store
reducer and change-event shape. Local
operations submitted through `Grid` enter grid undo/redo history;
`SyncCoordinator` observes each non-empty local transaction and owns its durable
mutation-ID record. Direct `Store.applyTransaction` calls deliberately bypass
grid read-only/history policy. Remote operations remain observable with
`source: "remote"` but enter neither local history nor outgoing synchronization.

```ts prelude="architecture" partial="requires surrounding host state" title="Partial example"
const checked = validateWorkbookSnapshot(JSON.parse(payload));
if (!checked.ok) throw new Error(checked.errors[0]?.message);

const outcome = grid.applyTransaction({
  patches: [
    {
      op: "set",
      addr,
      value: { kind: "literal", value: "authoritative input" },
      style: { backgroundColor: "#fde68a" },
    },
  ],
});
```

Loading a snapshot works differently, and checks the snapshot first. It creates every sheet,
loads runs of plain values in bulk, adds formulas, references and styles, then
calculates once the whole workbook is in place. It emits no change event, marks nothing unsaved,
and adds no undo entry. Export reads each sheet once, in data order, ignores local
sorts, filters and conditional formatting, and returns the non-empty cells in blocks,
the same blocks for the same workbook every time.

```ts prelude="collaboration" partial="requires surrounding host state" title="Partial example"
const saved = await adapter.load(documentId, signal);
const grid = createGridFromSnapshot(host, saved);
const sync = new SyncCoordinator(grid, adapter, {
  documentId,
  serverVersion: saved.version ?? 0,
});

await sync.ready();
const unsubscribeRemote = sync.subscribe(remoteOperationSource);
await sync.sendNext(); // host chooses send/retry timing
```

Each local grid transaction becomes one immutable `PendingCommit` with a stable
`clientMutationId` and explicit `baseVersion`. Records move from `pending` to
`sending`; an applied or duplicate response acknowledges store dirty state and
removes only the matching ID. Transport failure returns that record to `pending`,
so retry sends the same ID. A conflict remains `conflicted` with its local
operations intact and exposes server operations or a snapshot; Sheetwrite does
not silently merge ambiguous structural edits. See
[Collaboration and offline work](/docs/features/collaboration/) for durable storage, recovery,
presence, comments, version history, and the conservative rebase gate.

Remote operations must arrive at exactly `serverVersion + 1`. Older versions and
known mutation echoes are idempotently ignored; a gap emits `reload-required`
instead of guessing. Operations from the server apply with source `remote`, so
they repaint and recalculate without entering the outgoing queue.

The document does **not** include the selection, scroll position, the open editor
and its text cursor, search results, temporary highlights, renderer choice, the read-only setting
or the local zoom. Those belong to one user's view of the grid. `Workbook.activeSheet` is still
part of the document in schema 1.

Validation and protection check every local transaction, not only
what the user types in the cell editor. Validation policies can reject atomically, apply with a
warning, or allow input. Protected ranges refuse local edits unless your
`ProtectionResolver` allows them; the default is deny. `atomic` mode rejects a
transaction containing any denied operation, while `partial` mode filters denied
operations and reports them in `rejections`. Protection is client UX policy, not
server authorization. Remote operations intentionally bypass local protection.

A transaction applies all of its operations or none. When an operation would
break the workbook's structure, by moving part of a table or PivotTable or
splitting a merged cell, the whole transaction returns `rejected` with an
`invalid-operation` issue that names the operation's `operationIndex`. The
document is left as it was: the operations before it are rolled back, no
`change` event fires, and nothing is added to undo history. This holds for local
transactions, remote operations, and undo and redo.

An operation with nothing to change is skipped instead: its target no longer
exists or lies outside the sheet, or it is a local edit that clears part of a
spilled array, which Excel also leaves as it is. A remote operation that races a
structural edit is skipped the same way on every client. A transaction whose operations are all
skipped returns `noop` with reason `out-of-bounds`.

Rows and columns can be added for two reasons, and `addRows` and `addColumns` say which. With
`atEnd`, someone wants new rows: two people who add 5 each get 10. With `atEnd` and `automatic`, an
edit needs room, such as a paste, a spill or a pivot table: the sheet gets at least `at + count`
rows, so two people whose edits need 9 and 12 rows both get 12, and neither has to reload.

Applied storage transactions emit `change` with `transaction` (the operations
that committed), `changes` (per-cell before and after values), `commitReason`,
`source` (`local` or `remote`) and `epoch`. Remote operations still update formulas
and rendering, but do not re-enter outgoing persistence. Conflicts and no-ops
return explicit outcomes rather than throwing.

Sheet IDs remain stable across rename and reorder. Renaming rewrites canonical
cross-sheet formula source while preserving the stable formula-engine handle.
Removing a referenced sheet rewrites dependents to `#REF!`; undo restores the
sheet snapshot, formulas, styles, metadata, and dependencies. Removing the active
sheet selects the nearest surviving sheet. The final sheet cannot be removed.
All public document actions, including custom calls through `grid.actions`, are
no-ops when the grid is read-only.

### Cell values

A cell value is one of three shapes:

```ts prelude="architecture" partial="requires surrounding host state" title="Partial example"
type CellValue =
  | { kind: "literal"; value: string | number | boolean | null }
  | { kind: "error"; error: CellErrorCode } // a typed error constant such as "#N/A"
  | { kind: "formula"; src: string }; // authoritative source; "=" is optional at storage
```

An error value is one of Excel's error constants (`CELL_ERROR_CODES`):
`#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`, `#SPILL!`, `#CALC!` and `#GETTING_DATA`. It is what
a user gets by typing `#N/A` into a cell, as in Excel: formulas read it as an
error (`ISNA` is `TRUE`, `SUM` returns `#N/A`). The text `"#N/A"` is a literal.
`getCell(addr).error` names the error constant a cell holds; its `resolved`
value is the error's text. A packed `setBlock` names its error cells in
`block.errors`, as `[offset, error]` pairs, beside `formulas`.

To show another cell's value, write a formula that names it, such as
`{ kind: "formula", src: "=Data!A1" }`.
