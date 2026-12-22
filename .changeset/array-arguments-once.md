---
"@sheetwrite/wasm": patch
---

A function called once for each value of an array calculates its other arguments only once. `MATCH` or `XLOOKUP` of many values in a calculated list is several times faster, and `=LARGE(RANDARRAY(50),SEQUENCE(50))` takes every value from the same random numbers. Formulas such as `=SEQUENCE(SEQUENCE(1048576))`, which build a large array for each of a million values, end in `#NUM!` instead of freezing the page.
