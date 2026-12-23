---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

A cell past a sheet's last row or column is empty for formulas, as in Excel, no longer `#REF!`. A sheet opened from an Excel file ends at its last filled row, so formulas that look further down failed: with 8 filled rows, `=A20`, `=A5+A20`, `=SUM(A15:A20)`, `=INDEX(A1:A20,15)` and `=IF(A20="","empty",A20)` were all `#REF!`. They now give 0, the value of A5, 0, 0 and `empty`, and follow when the sheet grows and the cells get values.

This holds for names, other sheets, `OFFSET` and `INDIRECT` as well. A reference past Excel's own edge (row 1,048,576, column `XFD`) stays `#REF!`, and so does one to a deleted sheet, row or column.

A cell of a linked workbook without a saved value is empty too, wherever it lies. Excel saves no value for an empty cell, so `=[Budget.xlsx]Annual!A9` shows 0 and `=COUNTBLANK([Budget.xlsx]Annual!A1:A9)` counts it. If the other workbook has got a value there since, the formula shows it once the link is updated. A linked sheet that was never read stays `#REF!`: `ExternalLinkSheet.isUnread` in a snapshot says so, and XLSX import and export keep Excel's own mark for it.

**Upgrading:** if your app has sheets of a fixed size and relied on `#REF!` to notice a formula that points outside them, compare the reference with the sheet's `rowCount` and its columns instead.
