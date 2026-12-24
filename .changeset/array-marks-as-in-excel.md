---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A saved formula gets the array mark wherever Excel needs it to keep all its values. `=SUMPRODUCT(IF(A1:A5>2,1,0))` was saved without it, and Excel then showed 0 instead of 3. The same goes for `=SUM(Double(Prices)*2)`, with `Double` as a name for a `LAMBDA`, and for functions that Sheetwrite doesn't know.

In a file from an older Excel, `@` now stands where Excel shows it, also inside `LET` and `LAMBDA` and before `IF` and `CHOOSE`. `=INDEX(A1:A5,2)` no longer gets one.
