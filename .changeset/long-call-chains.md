---
"@sheetwrite/wasm": patch
---

A formula can no longer make a workbook unreadable by calling a value thousands of times, as in `=LAMBDA(x,x)()()()…`. It ended with "Maximum call stack size exceeded", and every later read of the workbook failed. More than 64 calls in a row are now refused, like functions nested more than 64 levels deep, and the cell shows `#VALUE!`.

A long measure could close the workbook, from about 175 added terms, and so could 32 measures that use one another with a few additions each. They now calculate, however many terms they add. Only a measure nested too deep is refused, with `#VALUE!`. A calculated pivot field nested too deep closed the workbook as well; it can now nest 64 levels, like a formula in a cell, and shows `#NAME?` beyond that. It can also have more than 128 operators in a row.
