---
"@sheetwrite/wasm": patch
---

Functions over lists, such as `SUM`, `COUNT` and `AVERAGE`, tell a typed value, a cell and an array apart as Excel does. Some sums change:

- A single value from `IF`, `CHOOSE`, `IFS` or `SWITCH` counts as typed, also when another branch is a range: `=SUM(5,IF(1,"2",A1:A3))` is 7, where it was 5.
- An empty cell that `IF`, `CHOOSE` or `IFERROR` picks for an array is 0: with an empty A1, `=MIN(5,IF({TRUE},A1))` is 0, where it was 5.
- `COUNTA` counts the empty values of an array: `=COUNTA(+A1:A5)` is 5 for five empty cells, where it was 0.
- A range written with one cell is one value: with 1 in A1, `=COUNT(A1:A1=1)` is 1, where it was 0.
- `AVERAGEA`, `MAXA`, `MINA`, `STDEVA`, `STDEVPA`, `VARA` and `VARPA` don't count an array's logical values, and only `AVERAGEA` counts its text, as 0: `=MINA(2,{TRUE})` is 2, where it was 1. An empty text as an argument is `#VALUE!`: `=AVERAGEA(2,"")` was 1.
- `ROWS` and `COLUMNS` of one value are 1, where they were `#VALUE!`: `=ROWS(5)`.

Other functions see the 0 for a picked empty cell too: `=IF({TRUE},A1)&""` is `"0"` in Excel, and so it is for `TEXTJOIN`, `LEN`, `MATCH` and `SORT`.
