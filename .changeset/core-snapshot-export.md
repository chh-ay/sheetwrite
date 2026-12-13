---
"@sheetwrite/core": patch
---

`exportSnapshot()`, and so every grid export, reads each distinct text from the engine once and decodes a sheet's formulas in one pass: on a 50,000-row sheet with 100,000 formulas the snapshot takes about 30% less time. The snapshot is unchanged.
