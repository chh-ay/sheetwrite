---
"@sheetwrite/wasm": patch
---

A formula that is calculated before the code of its functions has loaded in the browser now always gets its value once the code is there. `=IFERROR(AGGREGATE(18,4,A1:A9,0.5),"none")` could stay at `none` until the next edit, and `=AGGREGATE(18,4,A1:A9,0.5)` or `=LAMBDA(x,x*{1;2})(3)` at `#GETTING_DATA`. While it waits, a formula shows `#GETTING_DATA`; `IFERROR` and `ISERROR` no longer take that for an error of the formula.
