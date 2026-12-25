---
"@sheetwrite/wasm": patch
---

Array formulas no longer fail because of others in the same workbook. With `=UNIQUE(A:A)` and `=UNIQUE(B:B)`, the second could show `#NUM!` when the workbook opened, although each was right when typed. The same went for `FILTER`, `TOCOL` and other arrays whose size only their result tells, and for small arrays that came after one that is too large.
