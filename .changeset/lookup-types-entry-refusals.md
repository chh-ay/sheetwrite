---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
---

Lookups, N and T, and formula entry follow Excel more closely:

- The approximate search of MATCH (1 and -1), VLOOKUP and HLOOKUP with TRUE, and LOOKUP halves over the values of the lookup value's type only, as Excel's does. The text `"2"` no longer matches a number, `=LOOKUP(2,1/(A1:A9="x"),B1:B9)` skips the errors and finds the last match, a mixed list finds the last number or text of the key's type, and among equal values the last one is answered (`=MATCH(1,{1,1,1},1)` is 3, where it was 1). An unsorted list gives where the halving ends, as in Excel, where it gave `#N/A`.
- N and T of a range read its top-left cell (`=SUM(N(A1:A3))` is A1's number), where they gave `#VALUE!`.
- SEQUENCE and HYPERLINK run once for each cell of a range; each SEQUENCE element keeps the top-left value of its own sequence, as Excel gives 1 for `=SEQUENCE(5,,{1})`.
- Enter refuses what Excel refuses, with "There's a problem with this formula": a call of a known function with the wrong number of arguments (`=PI(1)`, `=AND()`) and a value where an argument must be a reference (`=COUNTIF(1/0,">1")`, `=ROW(1)`, `=OFFSET(1,0,0)`). Formula help marks the second kind too. Files and API calls that hold such formulas still load; the cell shows `#VALUE!`, which COUNTBLANK of a value now gives as well.
