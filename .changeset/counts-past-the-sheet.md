---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Formulas over a range that is longer or wider than its sheet count all of its empty cells, as in Excel. A file that ends at row 100 showed wrong numbers for `A1:A1000` or `A:A`, without an error:

- `COUNTBLANK`, `COUNTIF` and `COUNTIFS` count the empty cells past the last row or column when they match. `=COUNTBLANK(A1:A20)` over 8 rows with one empty cell shows 13, not 1.
- `SUMIFS`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` accept ranges on sheets of different length.
- `MATCH`, `XMATCH`, `XLOOKUP` and `LOOKUP` search the range as you write it: a range four columns wide is no list for `MATCH`, even if the sheet has only one of them, and searches that halve the range count its empty end.

Formulas nested in a range argument, such as `=MATCH(1,IF(…,A1:A2,1))` or `=COUNTIF(IF(…,A1:A2,B1:B2),1)` inside each other, no longer take two or three times as long with every level.
