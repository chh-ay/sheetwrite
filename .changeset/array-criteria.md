---
"@sheetwrite/wasm": patch
---

Give a result for every value when a function gets several at once. `=SUM(SUMIFS(B1:B9,A1:A9,{4,6}))` added up only the rows that match 4 and showed no error; it now adds the rows that match 4 and those that match 6, as Excel does. The same goes for `COUNTIFS`, `AVERAGEIFS`, `MAXIFS`, `MINIFS`, `CONCATENATE`, and for further arguments of functions such as `XLOOKUP` and `XMATCH` (the search mode), `DSUM` (the field) and `TOCOL`.
