---
"@sheetwrite/wasm": patch
---

`XLOOKUP` returns a whole row or column when its return range has several: `=XLOOKUP(6,A1:A6,B1:D6)` fills three cells, where it showed `#VALUE!`. The result works like any other range, for example in `INDEX`, `SORT` or `XLOOKUP(…):XLOOKUP(…)`. With several keys, each gives its first cell. A row as the return range for a column of keys is now `#VALUE!`, as in Excel, and no longer a wrong value.
