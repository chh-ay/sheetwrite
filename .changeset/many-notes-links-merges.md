---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Array formulas spill as in Excel beside other things on the sheet, and changes to those are faster:

- Only merged cells stop an array formula from spilling. Over cells with data validation or in a protected range it showed `#SPILL!`, where Excel shows the values. An array formula in a merged cell shows `#SPILL!` now, as in Excel.
- Adding many notes, links, merged cells or protected ranges one after the other no longer gets slower with each one.
- A new merge calculates only the array formulas again that it touches, not every formula of its sheet.
