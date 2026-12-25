---
"@sheetwrite/core": patch
---

A list of operations that removes a sheet and then moves cells onto it is refused as a whole, with "Sheet … does not exist". Before, `applyTransaction` removed the sheet, skipped the move and answered `applied`, and the grid threw "unknown sheet" with the sheet already gone.
