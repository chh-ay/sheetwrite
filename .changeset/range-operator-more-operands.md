---
"@sheetwrite/wasm": minor
---

Excel's range operator takes more operands. XLOOKUP and LAMBDA calls can now stand on either side of `:` and give the reference they return, as in Excel. In `=SUM(XLOOKUP(2,A1:A5,A1:A5):XLOOKUP(4,A1:A5,A1:A5))`, XLOOKUP gives the cell of its return range where it finds the key, the row of a return range as tall as its lookup column, or its fourth argument when the key is missing. `=SUM(A1:LAMBDA(r,r)(A3))` covers `A1:A3`; until now both gave `#VALUE!`. A LAMBDA call binds tighter than `:` and the space, so `LAMBDA(r,r)(A3)` is one operand, and OFFSET inside a LAMBDA takes a range bound to its parameter.

Formulas also read Lotus's `C1..C8` as `C1:C8`, as Excel does, and write it with `:`. `A1:Y1#`, the spill of a range, which Excel stores as `_xlfn.ANCHORARRAY(A1:Y1)`, now reads, writes and round-trips through XLSX, and gives `#REF!` as in Excel. Entry refuses `=_xlfn._TRO_ALL(C1:C8)` (an XLSX file's spelling of `C1.:.C8`), `=ROWS(C1. :C8)` and `=SUM(C1...C8)`, as Excel does.
