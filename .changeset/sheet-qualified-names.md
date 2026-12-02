---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
---

A formula can read a name scoped to another sheet through that sheet, as in Excel: `=OStrip1!FOREX` or `='5 Day Roll'!RollLiquids` reads the sheet's own name, then the workbook's. Before, such a formula did not parse and showed `#VALUE!`, also in an imported XLSX file. The formula follows a rename of the sheet, in a cell and in a defined name's formula, and reads `#REF!` once the sheet is deleted. The name box goes to a sheet-qualified name too.
