---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A pivot table whose source is no longer in the file no longer keeps the whole `.xlsx` file from opening. On a worksheet the pivot is left out, its cells keep their values, and `onWarning` names it. On a dashboard it shows `#REF!`.

Deleting the table that a pivot with measures reads works again: the pivot shows `#REF!`, and undo brings it back.

When the engine refuses a workbook, the error gives the engine's reason. Before, some errors blamed the cell limit instead.
