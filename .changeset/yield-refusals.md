---
"@sheetwrite/wasm": patch
---

`YIELD` and `ODDFYIELD` search as Excel does and give `#NUM!` where that search finds no yield: `=YIELD(44000,45000,15,95,100,2)`, with a coupon of 1,500%, was 6.6. They also find yields below -100%, which were `#NUM!`. Ordinary bonds keep their yields.
