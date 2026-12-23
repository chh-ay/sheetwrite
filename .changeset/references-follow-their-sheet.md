---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

A name read through a sheet, such as `=Plan!Rate`, now follows its sheet as `=Plan!A1` does.

- **A formula typed before its sheet exists** calculates as soon as a sheet is added or gets that name. `=Late!Rate` stayed `#REF!` before.
- **Renaming a sheet** also updates `=Plan!Rate` while `Rate` isn't defined yet, and keeps the name as you typed it.
- **Undoing an added or renamed sheet** gives back every formula as it was. A formula that was waiting for the sheet turned into `=#REF!` or got another sheet's name before.
- **`=INDIRECT("Late!B2")`** calculates when `Late` is added as the last sheet. It stayed `#REF!` before, until the next edit that recalculates it.
- **`IFERROR` works around a missing sheet:** `=IFERROR(Late!A1,0)` is `0`, no longer `#REF!`.

`CellStore.formulasAwaitingSheet` in `@sheetwrite/wasm` lists the formulas that wait for a sheet of a given name.
