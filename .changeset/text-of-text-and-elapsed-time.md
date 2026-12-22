---
"@sheetwrite/wasm": patch
---

`TEXT` gives Excel's results in more cases:

- Text that reads as a number is formatted as that number: `TEXT("7","00")` is "07". It was "7".
- Other text and logical values use the format's text section: `TEXT("abc","0.0;-0.0;0;>@<")` is ">abc<".
- `[h]`, `[mm]` and `[s]` alone show elapsed time, so `TEXT(1.5,"[h]")` is "36". They gave empty text, in cells too.
- `General` and `@` show a number as a cell of standard width does: `TEXT(1/3,"General")` is "0.333333333".
- A format without a digit before the point, such as `.0`, no longer loses the whole part: `TEXT(12.3,".0")` is "12.3". It was ".3".
- A number that misses the condition of a format's only section is shown as `General`: `TEXT(12.3,"[>=100]#")` is "12.3".
- A format Excel refuses, such as `"0 kg"` without quotes around the unit, is `#VALUE!`. Write `"0 ""kg"""` instead.

`NUMBERVALUE` reads dates, times and amounts, and `ADDRESS` puts quotes only around the sheet names that need them: `ADDRESS(1,1,,,"Sheet2")` is `Sheet2!$A$1`.
