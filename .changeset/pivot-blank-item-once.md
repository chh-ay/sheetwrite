---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

A pivot table over the data model no longer shows "(blank)" twice after an edit. It happened when the last row of an item got a blank value, in a pivot with fields of two tables on its rows and columns and only measures as values. The totals were right.
