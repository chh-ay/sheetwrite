---
"@sheetwrite/wasm": patch
---

A list or a range as a position of `INDEX` gives one result for each element, as in Excel: `=INDEX(A1:B9,{1;3},2)` returns two values, and `=INDEX(SORT(A1:B9,2,-1),SEQUENCE(3),{1,2})` the first three rows of the sorted table. Before, only the first element counted. `INDEX` of several rows and columns without a column is `#REF!` instead of `#VALUE!`.

A list as a count of `TAKE`, `DROP` or `TRIMRANGE` no longer counts as its first number. As in Excel, `=DROP(A1:B6,{0},1)` is `#VALUE!`, and `=TAKE({1,2;3,4},{1;2})` gives the first value of each result.
