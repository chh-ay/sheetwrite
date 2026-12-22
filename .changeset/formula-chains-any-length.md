---
"@sheetwrite/wasm": patch
---

A chain of formulas can be as long as the sheet. In a running balance, `=B1+A2` copied down, every row past 256 used to show `#NUM!`. This includes chains through `OFFSET` and `INDIRECT`.

A formula can name its own cell as the first argument of `OFFSET`, as in Excel. A running balance written as `=OFFSET(B2,-1,0)+A2` in B2 used to count as a circular reference and show 0.
