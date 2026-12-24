---
"@sheetwrite/wasm": patch
---

A calculated position, size or code that is a hair below a whole number counts as that number, as in Excel:

| Formula | Before | Now |
| --- | --- | --- |
| `=LEFT("abcdef",3-0.0000001)` | `ab` | `abc` |
| `=ROUND(1.23456,3-0.0000001)` | 1.23 | 1.235 |
| `=DATE(2024-0.0000001,1,1)` | 1/1/2023 | 1/1/2024 |
| `=INDEX(A1:A6,3-0.0000001)` | the second row | the third row |
| `=FLOOR.MATH(0.29*100)` | 28 | 29 |

- **Which functions:** `INDEX`, `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `SORT`, `SORTBY`, `SEQUENCE`, `RANDARRAY`, `LEFT`, `RIGHT`, `FIND`, `SEARCH`, `REPLACE`, `SUBSTITUTE`, `TEXTBEFORE`, `TEXTAFTER`, `ROUND`, `FIXED`, `DOLLAR`, `DATE`, `TIME`, `WEEKDAY`, `WEEKNUM`, `ADDRESS`, `CHAR`, `FACT`, `DB`, `SUBTOTAL`, `AGGREGATE`, `T.TEST`, `TDIST` and the field number of `DSUM` and its relatives. "A hair" is less than 0.00000024.
- **`MID`, `REPT`, `CHOOSE`, `OFFSET` and `ROUNDDOWN` cut the fraction off,** in Excel too.
- `FLOOR.MATH`, `CEILING.MATH`, `MROUND`, `ISEVEN` and `ISODD` read their number at 15 digits.
- `LEFT`, `RIGHT`, `MID` and `REPT` give `#VALUE!` for any number below zero, also for -0.000000001, where they gave empty text.
- `=INDEX(A1:B6,3,-0.000000001)` counts as column 0 again and no longer gives `#VALUE!`.
