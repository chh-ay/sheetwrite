---
"@sheetwrite/wasm": patch
---

Lookups in a list of formulas, such as `=IF(B1="","",B1)`, are as fast as in a list of values when several formulas read the list: `MATCH`, `XMATCH`, `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, and `COUNTIF`, `SUMIF` and their relatives. 4,000 lookups in 4,000 such rows took about a second after each edit of the list, and take a few milliseconds now.
