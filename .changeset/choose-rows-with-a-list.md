---
"@sheetwrite/wasm": patch
---

`CHOOSEROWS` and `CHOOSECOLS` take every element of a list or range: `=CHOOSEROWS(A1:B4,{1;3})` gives rows 1 and 3, where it gave only row 1. An error in the array now comes before one in the positions.

Lists in other arguments follow Excel too. `FILTER` returns the whole `if_empty` list, `EXPAND` refuses a list as its fill value, and `SORT`, `SORTBY` and `UNIQUE` with a list as their option give one value for each element. `SEQUENCE(2,{1;#N/A})` keeps the `#N/A` instead of `#NUM!`. `EXPAND` with a blank cell as its size, and `TAKE`, `DROP` and `FILTER` with an empty array argument, are `#VALUE!`.
