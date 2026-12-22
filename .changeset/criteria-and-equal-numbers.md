---
"@sheetwrite/wasm": patch
---

Criteria and comparisons match Excel:

- `COUNTIF`, `SUMIF`, `AVERAGEIF`, their `IFS` forms and the database functions read text that looks like a number, a date, a percentage or an amount as that number, so `COUNTIF(A1:A9,10)` also counts a cell with the text "10". Before, such cells were skipped without an error.
- An error is a criterion like any other: `COUNTIF(A1:A9,"#N/A")` counts the cells with that error, and `">#N/A"` orders them as Excel does. A database function no longer fails because its criteria hold an error.
- `"="` counts empty cells and `"<>"` the others, and spaces in a criterion count: `" abc"` is not "abc".
- `=`, `<`, `>`, `SWITCH` and criteria compare 15 digits, so `=0.1+0.2=0.3` is TRUE. Lookups, `UNIQUE` and sorting still compare every digit.
- A custom filter's `equals` keeps cells by the text they show, as Excel's filter does.
- `GCD`, `LCM` and `MULTINOMIAL` return `#VALUE!` for a logical value.
