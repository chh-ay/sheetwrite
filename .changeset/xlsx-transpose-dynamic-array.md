---
"@sheetwrite/wasm": patch
---

A formula that passes a range to `TRANSPOSE`, such as `=SUM(TRANSPOSE(A1:B2))`, is now written to XLSX as a dynamic array, as Excel saves it. Before, it was written as a legacy formula, and Excel showed `#VALUE!` because legacy evaluation intersects `TRANSPOSE`'s argument. A legacy formula from a file reads that way too, as `=SUM(TRANSPOSE(@A1:B2))`, as Excel shows it.
