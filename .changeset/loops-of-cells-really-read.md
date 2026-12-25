---
"@sheetwrite/wasm": patch
---

Only cells that a formula really reads can make a circular reference, as in Excel. `=INDEX(A1:A3,1)` in B1 and `=B1+1` in A2 counted as one, and both showed 0, although `INDEX` reads only A1.

Which of two array formulas gets the cells that both need now depends only on the sheet, not on what was calculated before.
