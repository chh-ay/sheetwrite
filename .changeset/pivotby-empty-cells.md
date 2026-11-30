---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
---

`PIVOTBY` and `GROUPBY` show nothing, as Excel does, in the cells of their result that hold no label: the corner above the row labels when there are no field headers, and the lower-level labels of a total row. They showed 0 before.
