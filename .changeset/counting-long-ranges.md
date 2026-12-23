---
"@sheetwrite/wasm": patch
---

Conditional counts and sums are more correct and faster:

- `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` read the summed cell only in rows that match, as Excel does. With a summed range from `INDIRECT` or `OFFSET`, a formula in another row that reads the result counted as a circular reference, and both showed 0.
- They and `COUNTIF`, `COUNTIFS` and `COUNTBLANK` are faster over long ranges. Over 1,000,000 numbers, `COUNTIF` and `COUNTIFS` take about 40% less time than in 0.8.1.
