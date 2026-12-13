---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Cells and `TEXT()` format numbers as Excel shows them, checked against texts read off in Excel 16.0 desktop. A negative that rounds to zero has no minus sign (`-0.004` with `0.00` is `0.00`). Scientific codes round on the 15 significant decimal digits (`0.365` with `0.0E+00` is `3.7E-01`), and a code with more than one integer placeholder shows engineering notation (`##0.0E+0` shows `12345` as `12.3E+3`). `_)` leaves a space in a cell as in `TEXT()`, a currency tag writes its symbol in `TEXT()` as in a cell (`[$€-407]`, `[$CHF]`), and commas after the last decimal place scale by thousands (`#,##0.0,,"M"`). A fraction code picks the fraction Excel picks, which is not always the closest one (`3.14159265` with `# ??/??` is `3  1/7 `). A date format shows serial 0 as January 0, 1900 and fractions of a second (`ss.000`) in cells; a negative serial or one past December 31, 9999 fills its cell with `#` and is `#VALUE!` in `TEXT()`, where cells used to show a wrong date or throw past about 100 million.
