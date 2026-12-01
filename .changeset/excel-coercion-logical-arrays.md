---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
---

Formulas coerce values as Excel does in more places:

- Empty or blank text is not a number: `=""+1`, `=IF(A1="","",A1)*2` with an empty A1, and `=SUM("",1)` return `#VALUE!` where they returned a number.
- AND, OR and XOR skip text and empty cells in a reference or an array, and return `#VALUE!` when no logical value is left, as Microsoft's pages say: `=AND(A1,TRUE)` is `TRUE` when A1 holds text, and `=AND()` and `=OR()` are `#VALUE!` where they were `TRUE` and `FALSE`. A bad value written as an argument is `#VALUE!` even after a `FALSE`.
- TRANSPOSE, SORT, UNIQUE, TAKE, DROP, CHOOSECOLS, CHOOSEROWS and FILTER read one cell or one value as a 1×1 array: `=TRANSPOSE(A1)` and `=SORT(5)` return the value where they returned `#VALUE!`.
- ADDRESS runs once for each cell of a range: `=ADDRESS(A1:A2,2)` spills `$B$1` and `$B$2`.
- NUMBERVALUE of empty text, and VALUE of an empty cell, are 0; TEXT formats an empty cell as 0; WEEKNUM of serial 0 or an empty cell is 0. These returned errors or empty text.
- SUMPRODUCT counts text in a one-cell reference as 0, and LARGE, SMALL, PERCENTILE.INC and QUARTILE.INC skip it, as they do in a range.
- COUNT skips error values and COUNTA counts them, in a range and as an argument, as Microsoft's COUNT and COUNTA pages say: over `{4, #N/A, 8, #DIV/0!}` COUNT is 2 and COUNTA is 4, where both returned `#N/A`. COUNTBLANK and SUBTOTAL's COUNT and COUNTA (2, 3, 102, 103) read errors the same way.
- `=PI(1/0)`, `=TRUE(1)` and `=NA(1)` return `#VALUE!` without evaluating the argument, as `=TODAY(1)` does.
