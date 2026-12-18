---
"@sheetwrite/wasm": patch
---

A formula can spill down a whole column. One array can hold 1,048,576 cells, a full column of the sheet, instead of 1,000,000, so `=SEQUENCE(1048576)` in A1 fills column A as it does in Excel, and the spills of a store can own two full columns in all. As in Excel, `SEQUENCE` returns `#VALUE!` when asked for more than 1,048,576 rows or columns, where it returned `#NUM!`.
