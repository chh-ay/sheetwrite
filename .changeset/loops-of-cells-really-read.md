---
"@sheetwrite/wasm": patch
---

Only cells that a formula really reads can make a circular reference, as in Excel. `=INDEX(A1:A3,1)` in B1 and `=B1+1` in A2 counted as one, and both showed 0, although `INDEX` reads only A1.

`XLOOKUP` reads the cells it returns from only when it finds something, and its fourth argument only when it doesn't. A circular reference in the other one turned the result into 0.

A spill that `OFFSET` or `INDIRECT` leads to its own cells is reported as a circular reference, as in Excel. With 7 in F8, `=OFFSET(F6,0,0,3,1)` in F4 showed 0, 0 and 7 without a word.

Two array formulas whose sizes depend on each other are a circular reference only if their sizes don't settle. Such a sheet could show values while you edited it, and 0 after opening it.

Which of two array formulas gets the cells that both need now depends only on the sheet, not on what was calculated before.

Two formulas that read the same cells no longer show an old value when an array fills those cells in the same calculation. With `=SEQUENCE(1+SUM(D2:D3))` in A1, `=SEQUENCE(2+H3)` in D1 and `=SUM(D2:D3)` in G1, G1 showed 0 instead of 2.
