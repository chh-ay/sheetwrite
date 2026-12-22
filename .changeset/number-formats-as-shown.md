---
"@sheetwrite/wasm": patch
---

`TEXT`, and Find in formatted cells, show more number formats as Excel does:

- With three sections and a condition in the first, the second takes the negative numbers and the third the rest: 4 in `[>=100]0;-0;0.0` is `4.0`.
- `TEXT` answers `#VALUE!` for more codes that Excel refuses, such as `#,##0 /` or a condition in the third section.
- `mm` after an hour means minutes even with a weekday or text in between: `TEXT(A1,"h ddd mm")`. After a second it does when the minutes aren't shown yet.
- `e` in a date format is the year, and `AM/PM` works on its own.
- A negative number in a date format is an error in every section. Elapsed times such as `[h]` still take it.
- A first section without a condition takes only numbers above zero when the second one has a condition: `0;[>=100]0.0`. A number that no section takes is an error.
- `0.` writes its decimal point, and `[<0]0` shows a negative number without its sign.
- Fractions use every digit of the number, `0 0/0` shows 1 as `1 0/1`, and one without a whole-number part ends at Excel's largest numerator: `TEXT(3E9,"?/?")` is an error.
