---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

A cell past a sheet's last row or column is empty for formulas, as in Excel, no longer `#REF!`. A sheet opened from an Excel file ends at its last filled row, so formulas that look further down failed: with 8 filled rows, `=A20`, `=A5+A20`, `=SUM(A15:A20)`, `=INDEX(A1:A20,15)` and `=IF(A20="","empty",A20)` were all `#REF!`. They now give 0, the value of A5, 0, 0 and `empty`, and follow when the sheet grows and the cells get values.

This holds for names, other sheets, `OFFSET` and `INDIRECT` as well. A reference past Excel's own edge (row 1,048,576, column `XFD`) stays `#REF!`, and so does one to a deleted sheet, row or column. A reference past the saved cells of a linked workbook also stays `#REF!`, because nobody knows what is there.

**Upgrading:** if your app has sheets of a fixed size and relied on `#REF!` to notice a formula that points outside them, compare the reference with the sheet's `rowCount` and its columns instead.
