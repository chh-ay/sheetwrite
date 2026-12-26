---
"@sheetwrite/wasm": patch
---

A `LAMBDA` that calls itself through many nested array functions gives `#NUM!` when it goes too deep. With `LET`, `XLOOKUP`, `VLOOKUP`, `LOOKUP`, `SUMPRODUCT`, `AGGREGATE` or `MODE` nested eight times, it could overflow the browser's stack, and then no cell calculated any more.

Such formulas reach `#NUM!` a little earlier: with eight nested `VSTACK` after 48 calls instead of 60. A plain recursion goes as deep as before, for example 226 calls of a `LAMBDA` with one parameter.
