---
"@sheetwrite/wasm": patch
---

The functions that came from Excel's Analysis ToolPak (EDATE, EOMONTH, WORKDAY, NETWORKDAYS, MROUND, QUOTIENT, RANDBETWEEN, the engineering, complex-number, Bessel and security functions, and others) return `#VALUE!` for a reference to more than one cell where they take one value, as Excel does: `=EDATE(A1:A2,1)` is `#VALUE!`, while `=EDATE(A1:A2+0,1)` and `=EDATE({1;2},1)` still return one date for each element. NPV's rate, SUBTOTAL's and AGGREGATE's function number, XLOOKUP's lookup value, RANK.EQ's number, TEXTSPLIT's and REGEXEXTRACT's text, MUNIT's size, MAKEARRAY's counts and REDUCE's initial value now run once for each cell of a range, and each element of a function that returns an array keeps its top-left value. AGGREGATE's functions 1 to 13 return `#VALUE!` for an array or a computed value instead of a reference, as Excel does.
