---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

A formula finds a sheet by its name only, as in Excel. It used to try the sheet's `id` first. In a workbook where the sheet with the id `sheet1` was renamed to "Data" and a new sheet was named "Sheet1", `=sheet1!A1` read the "Data" sheet and `=Sheet1!A1` the new one; now both read "Sheet1". `INDIRECT` follows the same rule.

If your code writes formulas with sheet ids, write the names instead: `=sales-2024!A1` becomes `='Sales 2024'!A1`. An id that is no sheet's name now shows `#REF!`.
