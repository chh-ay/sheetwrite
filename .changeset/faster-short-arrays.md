---
"@sheetwrite/wasm": patch
---

Array formulas over a few cells are calculated faster. Conditions and arithmetic such as `=SUMPRODUCT((A1:A5=3)*B1:B5)` take about 20% less time, and functions of one value over a long range, such as `=SUM(LEN(A1:A1000))`, about 10% less.
