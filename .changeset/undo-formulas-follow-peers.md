---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

Undo and redo no longer bring back a formula that reads the wrong cells after someone else inserts or deletes rows or columns. After you cleared `=B8*2` and someone else inserted a row above row 8, undo brought back `=B8*2`; it now brings back `=B9*2`, as the formula would read if you had never cleared it. This also covers pasted formulas, deleted sheets and deleted defined names, and a sheet that someone else renames.

`@sheetwrite/wasm` has `formulaAfterEdit` in place of `shiftFormulaAxis`, `moveFormulaAxis` and `moveFormulaCells`. It takes the edit as one array of numbers and also follows references that name the edited sheet. `renameFormulaSheet` is new.
