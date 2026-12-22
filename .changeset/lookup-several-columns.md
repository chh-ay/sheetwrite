---
"@sheetwrite/wasm": patch
---

`VLOOKUP` and `HLOOKUP` with an array of column or row numbers match Excel: a missing key, or a number the table doesn't have, gives one error for the whole call, and with several keys only the first number counts, so `=SUM(VLOOKUP({4;8},A1:B6,{1,2},FALSE))` no longer adds cells that Excel leaves out.

`XMATCH`, `LOOKUP` and `XLOOKUP` accept a calculated value as their list, as in `=XMATCH(5,SUM(A5))`, which gave `#VALUE!`. `COUNT` and `COUNTA` treat an array that fails as a whole as one error.
