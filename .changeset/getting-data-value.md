---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

A `#GETTING_DATA` that a file holds as a value is an ordinary error again, as in Excel, also when other formulas pass it on: with `=A1` in B1, `=IFERROR(B1,"x")` shows `x` instead of loading forever. And a formula that reads a cell of a page that isn't loaded yet waits for it: `=IFERROR(Data!A6,0)` used to show 0 until the page arrived.
