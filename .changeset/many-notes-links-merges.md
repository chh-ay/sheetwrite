---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Fewer things stop an array formula from spilling, and changes to notes, links, merged cells and protected ranges are faster:

- Data validation no longer stops an array formula from spilling. It showed `#SPILL!`, where Excel shows the values. Protected ranges no longer stop it either.
- An array formula in a merged cell shows `#SPILL!` now, as in Excel.
- Adding many notes, links, merged cells or protected ranges one after the other no longer gets slower with each one.
- A new merge calculates only the array formulas again that it touches, not every formula of its sheet.
