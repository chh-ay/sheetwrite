---
"@sheetwrite/formulas": patch
---

Some statistical functions now return the errors Microsoft documents for them. `CRITBINOM` returns `#NUM!` for an alpha of 0 or 1, as `BINOM.INV` already did. `SKEW.P` returns `#DIV/0!` for fewer than three values. `TRIMMEAN`, `PERCENTILE.EXC`, `QUARTILE.EXC`, `PERCENTRANK.INC` and `PERCENTRANK.EXC` ignore text in a one-cell data reference, as they do in a range, so `=TRIMMEAN(A1,0.2)` is `#NUM!` when A1 holds the text `"2"`.
