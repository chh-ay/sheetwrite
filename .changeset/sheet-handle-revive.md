---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Undo works again after a sheet was removed and brought back. When the removal was undone, or another collaborator restored the sheet, two things stayed broken: undoing an earlier edit of a range that holds a cell reference to that sheet did nothing, and a conditional format whose formula reads that sheet stopped applying. A sheet that comes back now keeps the engine handle it had (the engine's new `reviveSheet`), so the earlier undo steps and the rule read it again.

A new sheet never takes the ID of a removed one. `grid.addSheet` without an `id`, Copy Sheet, New Dashboard and the PivotTable dialogs make up an ID that no sheet of the grid has had, where they used to reuse the first free one (`sheet`, `sheet-2`). An `id` the host passes is used as before; the ID of a removed sheet means that sheet and brings its identity back, so pass it only to add that sheet back.
