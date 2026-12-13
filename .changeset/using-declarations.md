---
"@sheetwrite/core": minor
---

Grids, headless workbooks, spreadsheet shells, sync and collaboration sessions, pending-commit storage and history archives work with `using` declarations. `Grid` (also as the framework adapters re-export it), `SpreadsheetShell`, `SheetwriteStore`, `SyncCoordinator`, `PresenceCoordinator`, `CommentCoordinator`, `IndexedDbPendingCommitStorage` and `HistoryArchive` have a `[Symbol.dispose]()` that calls their `destroy()`, `dispose()`, `close()` or `releaseMemory()`, so the resource is freed when the block ends, also when a line in it throws:

```ts
// Before: a throw between the two lines leaked the store's WASM memory.
const store = SheetwriteStore.fromSnapshot(snapshot);
check(store);
store.dispose();

// After
using store = SheetwriteStore.fromSnapshot(snapshot);
check(store);
```

In TypeScript, `using` needs `"ESNext.Disposable"` (or `"ESNext"`) in `lib`, or `@types/node`. The existing methods are unchanged, and code that does not use `using` needs no change.
