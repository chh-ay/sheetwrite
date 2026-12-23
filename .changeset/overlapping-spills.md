---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

When two spilled arrays want the same cell, the one that held it first keeps it, as in Excel, and the workbook remembers that. Before, the winner depended on what your copy had calculated last. With `=SEQUENCE(1,3)` in A8 and then `=SEQUENCE(3)` in B6, a saved workbook could open with other values than it was saved with, and two people could see different ones.

- Undo and redo bring the earlier array back, and inserted, deleted, sorted and moved cells take the choice along.
- XLSX files keep it too, in the range that Excel saves with each array.
- The sheet has the new list `spillHolders`, and the document the new operation `setSpillHolders`. An edit adds the operation by itself where it is needed, so a host only has to store and forward it like the others.

**Upgrade:** a workbook saved before has no such list. If two arrays in it want the same cell, the formula that comes first in the sheet, row by row, gets it. Everyone who edits a document together needs this version, because an older one refuses the new operation.
