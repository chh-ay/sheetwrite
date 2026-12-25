---
"@sheetwrite/wasm": patch
---

A recursive `LAMBDA` whose body nests functions that give arrays, such as `VSTACK`, `HSTACK`, `TOCOL` or `IF` over an array, gives `#NUM!` a little earlier: with eight nested `VSTACK` and `HSTACK` after 49 calls instead of 60. Before, it could use up to 90% of the browser's stack. Other recursion goes as deep as before, for example 226 calls of a `LAMBDA` with one parameter.
