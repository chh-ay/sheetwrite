---
"@sheetwrite/wasm": patch
---

Five formula results now match Excel:

- `GETPIVOTDATA` returns one value for each item in a list or range, as `GETPIVOTDATA("Sales",A3,"Region",{"East","West"})` does in Excel, instead of only the first item's. A report filter field names the one item its filter shows, an item may be text that writes a number (`"2020"`), a pair the pivot shows with no data is 0, and an error as an item is `#REF!`.
- Text longer than 32,767 characters, where an emoji counts two: `REPT`, `SUBSTITUTE` and `REPLACE` return `#VALUE!`, `CONCAT`, `TEXTJOIN`, `VALUETOTEXT` and `ARRAYTOTEXT` return `#CALC!`, and `&` and `CONCATENATE` cut the text. `REPT` also returns `#VALUE!` for text longer than 255 characters to repeat, and `TYPE`, `ERROR.TYPE`, `N` and `T` treat such long text as Excel does. Such text is `#VALUE!` as a criterion of `COUNTIF`, `SUMIF` and the other `*IF` and `*IFS` functions, as the lookup value of `MATCH`, `LOOKUP`, `VLOOKUP` and `HLOOKUP`, and as the text `SEARCH` looks for.
- `FORMULATEXT`, `ISFORMULA`, `ROW`, `ROWS`, `COLUMN`, `COLUMNS`, `ISREF` and `CELL("address")`, `CELL("row")` or `CELL("col")` can read the formula's own cell, which returned `#CYCLE!`. `ROW`, `ROWS`, `COLUMN` and `COLUMNS` of a union return `#REF!`.
- `HSTACK` and `VSTACK` stack a 3-D reference such as `Jan:Mar!A1:B2`, one sheet after another, instead of returning `#VALUE!`.
- Database functions such as `DSUM` accept a criterion under a blank header or a header that is no field name: a formula such as `=B2>6` tests each record, and a constant passes every record when it is TRUE or a number other than 0. These returned `#VALUE!`.
