---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`COUNTIF`, `COUNTIFS`, `SUMIF` and `SUMIFS` with a number as the criterion recalculate faster over short ranges. Which numbers count as equal at 15 digits is now worked out only when a cell comes that close. Numbers below 1E-294 equal themselves: `=COUNTIF(A1:A3,4E-308)` could show 0 although a cell held that number.
