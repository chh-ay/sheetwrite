---
"@sheetwrite/wasm": patch
---

`COUNTIF`, `SUMIF`, `AVERAGEIF`, their `IFS` forms, `MAXIFS`, `MINIFS` and `COUNTBLANK` are faster over long ranges. Over 1,000,000 cells, `COUNTIF`, `COUNTIFS` and `SUMIFS` take a third to almost half less time than in 0.8.1.
