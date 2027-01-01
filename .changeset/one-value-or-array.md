---
"@sheetwrite/wasm": patch
---

Formulas that could give an array but end in one value, or fail, give the same results as in Excel in more places:

- `TYPE` looks at the result and not at how the formula is written: `=TYPE(LET(p,A1:A3,SUM(p)))` is 1 and not 64.
- An error in place of an array is the result of the whole function: `=ROWS(VSTACK(IF(TRUE,NA(),A1:A3),1))` is `#N/A` and not 2.
- A `LAMBDA` can handle an argument that fails: `=LAMBDA(x,IFERROR(x,0))(FILTER(A1:A3,A1:A3>99))` is 0 and not `#CALC!`.
