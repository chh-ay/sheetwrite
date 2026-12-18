---
"@sheetwrite/wasm": patch
---

Formulas give Excel's results at the edges of numbers. A number written in a formula, or read from text, keeps 15 significant digits as in Excel, so `=0.30000000000000004` is 0.3, and a formula with a number above 9.99999999999999E+307 does not enter. A result too small for a normal number is 0, as `=2^-1030` is in Excel, and no result is negative zero. SIN, COS and TAN return `#NUM!` from 2^27 on; SINH and COSH return `#NUM!` from 710; ASINH and ACOSH from 1E155; ACOS, ASINH, ACOSH and ATANH give Excel's own digits near their edges. IRR and RATE return `#VALUE!` for a guess at or below -1 and find their root to the last digits; MROUND returns `#NUM!` when the number over the multiple overflows; and LINEST's F statistic for an exact fit is `#NUM!`.
