---
"@sheetwrite/wasm": patch
---

`MATCH`, `VLOOKUP` and `HLOOKUP` exact match accept `*`, `?` and `~` wildcards, as in Excel: `MATCH("c*",{"ab","cd"},0)` is 2. A pattern matches text only, never a number, a logical value or an empty cell, and the approximate match types compare it as plain text, as Excel does.
