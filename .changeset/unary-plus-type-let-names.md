---
"@sheetwrite/wasm": patch
---

Three formula results now match Excel.

- Unary plus returns its operand unchanged. Text stays text and a blank stays blank: `=+A1` shows `2` as text when A1 holds the text `"2"`, and `=ISBLANK(+A1)` is `TRUE` for an empty A1.
- `TYPE` of a range, or of a call that makes an array, is 64: `=TYPE(ABS(C1:C2))` is 64, as `=TYPE(C1:C2)` is.
- A LET or LAMBDA name that reads as an R1C1 reference inside the sheet (`C1`, `R5`, `RC1`) or that has a `$` is refused when the formula is entered, as Excel refuses `=LAMBDA(C1,C1+1)(2)`. Other A1-like names, such as `R1C1`, are still taken.
