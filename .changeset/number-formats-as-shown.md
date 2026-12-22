---
"@sheetwrite/wasm": patch
---

`TEXT`, and Find in formatted cells, show more number formats as Excel does:

- `mm` after an hour or a second means minutes even with a weekday or text in between: `TEXT(A1,"h ddd mm")`.
- `e` in a date format is the year, and `AM/PM` works on its own.
- A negative number in a date format is an error in every section.
- A first section without a condition takes only numbers above zero when the second one has a condition: `0;[>=100]0.0`. A number that no section takes is an error.
- `0.` writes its decimal point, and `[<0]0` shows a negative number without its sign.
- Fractions use every digit of the number, and one without a whole-number part ends at Excel's largest numerator: `TEXT(3E9,"?/?")` is an error.
