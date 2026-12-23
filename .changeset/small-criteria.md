---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`COUNTIF`, `COUNTIFS`, `SUMIF` and `SUMIFS` with a number as the criterion recalculate faster over short ranges. Which numbers count as equal at 15 digits is now worked out only when a cell comes that close.
