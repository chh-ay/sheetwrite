---
"@sheetwrite/wasm": patch
---

A formula can no longer make a workbook unreadable by calling a value thousands of times, as in `=LAMBDA(x,x)()()()…`. It ended with "Maximum call stack size exceeded", and every later read of the workbook failed. More than 64 calls in a row are now refused, like functions nested more than 64 levels deep, and the cell shows `#VALUE!`.
