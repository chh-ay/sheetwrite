---
"@sheetwrite/wasm": patch
---

Everyday functions read unusual arguments as Excel does:

- `AND`, `OR` and `XOR` skip text written as an argument that isn't a logical value: `=OR(3,4,"abc")` is TRUE, not `#VALUE!`.
- `MODE`, `MODE.SNGL` and `MODE.MULT` skip written text and TRUE or FALSE. Of several values that are equally frequent, `MODE.SNGL` gives the first, not the smallest.
- The complex number functions read text without `i` or `j` as any number written as text: `=IMREAL("50%")` is 0.5, and dates and times work too. Empty text is `#NUM!`.
- The functions from the Analysis ToolPak refuse TRUE and FALSE: `=EDATE(TRUE,1)` is `#VALUE!`.
- `CUMPRINC` and `CUMIPMT` round a start such as 2.5 up, take a loan with a part of a period, and keep their digits at a high rate.
- `DB` accepts a period or a life below 1.
- `INDEX` selects a whole row or column for FALSE and for text such as `"50%"` that rounds down to 0.
- `LOOKUP` reads on past a result range that is shorter than its list.
- `=COUNTBLANK(#REF!)` is `#REF!`.
