---
"@sheetwrite/wasm": patch
---

`TEXT` and cells show rarer number formats as Excel does:

- A `#` behind a `0` shows nothing without a digit: 0.5 with `0##` is `01`, where it was `001`. Group commas count their places across text: 1234567.891 with `0"x"#,##0` is `1,23x4,568`.
- A comma after text is text, and it groups or scales only directly behind a digit. With an exponent, commas and `%` scale nothing: 12.3 with `0E+0,` is `1E+1`, where it was `1E-2`.
- Fractions take text around the slash, `%`, and digits behind them: 0.5 with `?"x"/?` is `1x/2`. A number too large for the denominator of `?/100` is `#VALUE!`. With digits behind a written denominator, as in `?/8 0`, Excel finds the fraction freely, and so do we: 1/12 is `1/8 20`.
- The number under a fraction can stand behind text: 2.75 with `0/[$€-407]10` is a fraction over 10. A fraction of zero takes the room of `0/1`, and none with `# #/#`: 5 is `5`, where it had four spaces behind it. A denominator with `0` keeps its places: 0.5 with `#/0#?0` is `1/020`.
- An empty `?` in front of a group comma makes that a space, too, so numbers with `??,???` stand in line.
- `.0` shows the fraction of a second behind any unit of a date or time, so 45000.123 with `h:mm.0` is `2:57.2`, where it was `2:57.0`.
- With `[h]`, `[m]` or `[s]`, the largest unit counts on wherever it stands: 1.5 with `[h]h` is `3636`. Behind another unit it shows the number that Excel shows there, which isn't the hours: 45000.123 with `d [h]` is `15 184`.
- `b` is the Buddhist year, `aaa` the name of the day, and `A/P` works alone.
- A condition that no section meets is `#VALUE!` with `General` or a text section, as in `[>=100]General`.
- `AM/PM` changes only the last hour before it, and each fraction of a second has its own digits. Seconds or minutes in front of `[s]` or `[m]`, as in `ss [s]`, are `#VALUE!`.
- The formula bar and CSV files treat a cell as a date, a time or a percentage whenever its format makes it one, also with `mmmm`, `aaa`, `e`, `0.0%_)` or `0%" of all"`. Before, they showed such a cell's plain number.
