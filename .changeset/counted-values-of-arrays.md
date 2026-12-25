---
"@sheetwrite/wasm": patch
---

`AVERAGEA`, `MAXA`, `MINA`, `STDEVA`, `STDEVPA`, `VARA` and `VARPA` read arrays as Excel does. A logical value in an array isn't counted, and only `AVERAGEA` counts a text there, as 0: `=MINA(2,{TRUE})` is 2, where it was 1. An empty text as an argument is `#VALUE!`: `=AVERAGEA(2,"")` was 1.
