---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

Workbooks with many defined names open much faster, because a workbook's names are set in one step and a changed name recalculates only what uses it.

- **A workbook with a name that can't be used** still doesn't load, and the error now says why: the name isn't allowed, a table has it, its formula doesn't parse, or its sheet or range is missing.
- **Undoing the removal of a sheet** also brings back the formulas and names that read a name through it, such as `=Plan!Rate`. They stayed `#REF!` before, until the workbook was opened again.
- **Breaking in `@sheetwrite/wasm`:** `CellStore.setNames` replaces `setNamedFormula` and `setNamedRange`. It takes one name or many and returns the ones it left out, each with a reason:

  ```ts
  // before
  store.setNamedFormula("Rate", -1, "=0.2");
  store.setNamedRange("Prices", -1, sheet, 0, 0, 9, 0);
  // now
  store.setNames(["Rate", "=0.2", "Prices", ""], Int32Array.of(-1, -1, 0, 0, 0, 0, -1, sheet, 0, 0, 9, 0));
  ```
