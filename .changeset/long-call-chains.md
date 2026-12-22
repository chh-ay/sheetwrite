---
"@sheetwrite/wasm": patch
---

A formula can no longer make a workbook unreadable by calling a value thousands of times, as in `=LAMBDA(x,x)()()()…`. It ended with "Maximum call stack size exceeded", and every later read of the workbook failed. More than 64 calls in a row are now refused, like functions nested more than 64 levels deep, and the cell shows `#VALUE!`.

Long measures and calculated pivot fields no longer stop the engine either. A measure with about 175 additions did, and so did 32 measures that name one another with a few additions each. A chain of operators now calculates at any length, and a measure nested too deep shows `#VALUE!`. A calculated field also accepts more than 128 operators in a row; it can nest 64 levels deep, like a formula in a cell.
