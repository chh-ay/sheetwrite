---
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Protected ranges, and the keys, headers and languages of columns, follow their cells when somebody changes an XLSX file in Excel or LibreOffice. If a row is inserted there, the lock is on the same cells when Sheetwrite opens the file again. Before, it stayed on the old address, so other cells were locked and the right ones open. Sort keys, view filters, long lists of choices and PivotTables that only Sheetwrite knows follow, too.

- A sheet copied in Excel is locked like the one it comes from.
- If the cells of a protected range were deleted, a warning names it.
- After sorting, a protected range stays in its place, as in Sheetwrite itself.

For this, Sheetwrite writes hidden names such as `_sheetwrite_marks_1a2b_1` into the file. Excel's Name Manager doesn't show them. If they are gone, everything stays on its old address, and a warning says which protected ranges to check.
