---
"@sheetwrite/core": minor
---

Typing an error constant into a cell stores an error value, as in Excel. `#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!` and `#N/A`, in any letter case, are errors to formulas: `ISNA` is `TRUE` for a typed `#N/A`, `SUM` returns it, and the status bar counts it as an error. A leading apostrophe or the Text format keeps the entry as text, and Excel's newer errors, such as `#SPILL!`, stay text when typed. Copy and paste, Paste Values, the fill handle, Ctrl+D, undo and snapshots keep a typed error an error, and the editor opens it as typed.

**Migration:** `CellValue` has a fourth kind, `{ kind: "error", error: CellErrorCode }`, so a `switch` or `if` chain over `CellValue.kind` needs an `error` case. `CELL_ERROR_CODES` lists the seven codes. `ResolvedCell.error` names the error constant a cell holds; its `resolved` is still the error's text. A packed `setBlock` names its error cells in `block.errors` (`[offset, error]` pairs), and `ClipboardWindowView.errors` lists them in a clipboard read. Snapshots keep `schemaVersion: 1`; a snapshot that holds a typed error is refused by an older Sheetwrite, which names the cell value it cannot read.
