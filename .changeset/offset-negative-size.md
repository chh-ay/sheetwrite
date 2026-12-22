---
"@sheetwrite/wasm": patch
---

`OFFSET` accepts a negative height or width, as Excel does: `=SUM(OFFSET(A10,0,0,-3))` adds the three cells that end at A10. It used to give `#VALUE!`. A height or width of 0 now gives `#REF!`, also as in Excel.
