---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Undo no longer replaces your server's values with blanks. An edit over cells
that `getRows` had not delivered yet was accepted, and undoing it wrote a blank,
or the text `#GETTING_DATA`, into those cells and sent it on. The grid now
refuses such an edit and says why beside the cell: typing, pasting, filling,
clearing, formatting, merging, moving and sorting, in dense and paged storage.
Sorting a range with `permuteRows` in a paged sheet no longer blanks rows that
are not loaded, and copying a cell that is still loading no longer puts
`#GETTING_DATA` on the clipboard.

Undo of an edit over a typed error value, such as `#N/A`, brings back the error
instead of its text, so `ISNA` of the cell is true again.

Deleting a sheet whose cells are not all loaded clears the undo history, as
deleting a sheet does in Excel.

**Breaking:**

- Before: `applyTransaction` answered `{ status: "noop", reason: "incomplete-data" }`.
  After: `{ status: "rejected", issues: [{ kind: "incomplete-data", ranges, message, … }] }`.
  Load `ranges`, then apply the transaction again.
- `CellChange.oldValue` is `null` for a cell that was not loaded before the change.
- `store.canApplyLocally` is gone; apply the transaction and read its result.
- `store.captureRangeHistory` throws `IncompleteDataError` when the range holds
  cells that are not loaded.
