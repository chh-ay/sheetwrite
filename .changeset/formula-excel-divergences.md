---
"@sheetwrite/wasm": patch
---

`TEXT` reads any date or time format code, as Excel does: `=TEXT(40944,"d mmm yyyy")` is `5 Feb 2012` and `=TEXT(0.5,"h:mm AM/PM")` is `12:00 PM`, with day and month names, `A/P`, elapsed `[h]`, `[mm]` and `[ss]`, and fractions of a second. Before, only nine fixed codes worked and any other gave the serial number.

MEDIAN, LARGE, SMALL, PERCENTILE.INC and QUARTILE.INC ignore text in a one-cell reference, as they do in a range, and MEDIAN with no numbers is `#NUM!`: with `A1` holding the text `"2"`, `=LARGE(A1,1)` and `=MEDIAN(A1)` are `#NUM!` instead of `2` and `0`.

MDETERM, MAP, BYROW, BYCOL, REDUCE and SCAN read a single number as a 1×1 array: `=MDETERM(5)` is `5` and `=MAP(3,LAMBDA(a,a+1))` is `4` instead of `#VALUE!`.
