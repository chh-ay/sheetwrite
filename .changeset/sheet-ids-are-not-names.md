---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

A formula finds a sheet by its name only, as in Excel. It used to try the sheet's `id` first. In a workbook where the sheet with the id `sheet1` was renamed to "Data" and a new sheet was named "Sheet1", `=sheet1!A1` read the "Data" sheet and `=Sheet1!A1` the new one; now both read "Sheet1". `INDIRECT` follows the same rule.

**Breaking:** a sheet id in a formula no longer works. `='sales-2024'!A1` becomes `='Sales 2024'!A1`. An id that is no sheet's name shows `#REF!`; an id that is also another sheet's name now reads that other sheet. This applies to saved workbooks too: if your code wrote ids into formulas or `INDIRECT` texts, replace them with the names before you load the workbook.
