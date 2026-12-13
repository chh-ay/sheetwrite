---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Undo works again after a sheet was removed and brought back. When the removal was undone, or another collaborator restored the sheet, two things stayed broken: undoing an earlier edit of a range that holds a cell reference to that sheet did nothing, and a conditional format whose formula reads that sheet stopped applying. A sheet that comes back now keeps the engine handle it had (the engine's new `reviveSheet`), so the earlier undo steps and the rule read it again.
