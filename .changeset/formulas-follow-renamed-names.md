---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

In an edit of `Workbook`, formulas follow a renamed defined name, as in Excel: after `Total` becomes `Orders`, `=Total+1` is `=Orders+1` and keeps its value. The names in rules, charts and sparklines follow too, and so do formulas that an undo brings back. The grid doesn't use these edits yet.

A formula can name the workbook's own name with `[0]!`, as Excel's files do: `=[0]!Rate+1` reads the workbook's `Rate` also on a sheet that has a `Rate` of its own, or beside a variable `rate` of `LET`. Until now it gave `#NAME?`. Renaming never changes a result, so a renamed name gets this form where its new name alone would mean something else.
