---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Comparing two versions names removed, added and moved rows and columns. Before, `archive.diffVersions` and the **Version History** panel left out a deleted row with its data, and could say "No changes between these versions" when a row was deleted or moved.

- `HistoryDiffPage` has a new `lines` list: which rows and columns were added, removed or moved, and by whom.
- The cells of removed rows and columns are in the new `removedCells` and `removedDetails`. With `cells`, they count towards `maxEntries`.
- When an automatic version between the two was removed, the cells of rows and columns added in that time are compared, too.
- If a part of the versions can't be compared, `diffVersions` rejects with the code `integrity`. Before, that part counted as unchanged.

**Breaking:** `HistoryDiffCursor` has a new field, `removed`. Pass a `cursor` back unchanged, as before; don't build one yourself.

**Breaking:** in `@sheetwrite/wasm/history`, `DiffKernel` has new methods. A call that can't answer throws an error with the reason.
