---
"@sheetwrite/core": minor
---

Undo and redo return to exactly the values each step had:

- Undo no longer loses a step. After typing into a row and deleting that row,
  the second undo brought back nothing and undid the step before the typing.
- A single change that adds, deletes or moves cells and also writes some is
  undone from its last operation to its first. Deleting row 2 and typing in
  row 5 in one transaction lost the value that row 6 had, and redo wrote into the
  wrong row. Moving cells and then merging over them could not be undone at all.
- When someone else deletes some of the rows a step wrote, undo restores the
  others. When all of them are gone, undo says so and changes nothing, instead of
  undoing the step before it.

`history-step` events have a new field, `shortened`, which is `true` when someone
else deleted cells of the step.
