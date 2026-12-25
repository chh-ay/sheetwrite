---
"@sheetwrite/wasm": patch
---

`TEXT` and cells show rarer number formats as Excel does:

- A `#` behind a `0` shows nothing without a digit: 0.5 with `0##` is `01`, where it was `001`. Group commas count their places across text: 1234567.891 with `0"x"#,##0` is `1,23x4,568`.
- A comma after text is text, and it groups or scales only directly behind a digit. With an exponent, commas and `%` scale nothing: 12.3 with `0E+0,` is `1E+1`, where it was `1E-2`.
- Fractions take text around the slash, `%`, and digits behind them: 0.5 with `?"x"/?` is `1x/2`. A number too large for the denominator of `?/100` is `#VALUE!`. With digits behind a written denominator, as in `?/8 0`, Excel finds the fraction freely, and so do we: 1/12 is `1/8 20`.
- `.0` shows the fraction of a second behind any unit of a date or time, so 45000.123 with `h:mm.0` is `2:57.2`, where it was `2:57.0`.
- With `[h]`, `[m]` or `[s]`, the largest unit counts on wherever it stands: 1.5 with `[h]h` is `3636`. Behind another unit it shows the number that Excel shows there, which isn't the hours: 45000.123 with `d [h]` is `15 184`.
- `b` is the Buddhist year, `aaa` the name of the day, and `A/P` works alone.
- A condition that no section meets is `#VALUE!` with `General` or a text section, as in `[>=100]General`.
- The formula bar and CSV files treat a cell as a date or a time whenever its format shows one, also with `mmmm`, `aaa`, `e` or `AM/PM`. Before, they showed such a cell's plain number.
