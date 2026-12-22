---
"@sheetwrite/wasm": patch
---

`PREVIOUSYEAR` and `NEXTYEAR` accept a year end inside a month, as Excel does. With `"7/20"`, the previous year now runs from July 21 through July 20; it used to run from July 1 through June 30.
