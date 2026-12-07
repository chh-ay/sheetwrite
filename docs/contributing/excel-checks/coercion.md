---
id: coercion
alias: 25
issue: "none"
input: "sheet `coercion` of `excel-checks-0.8.0.xlsx`, then a new workbook"
result: "`excel-checks-0.8.0-excel.xlsx`; record whether Excel refuses each formula of step 2"
---

# Coercion the function pages don't state

Microsoft's pages for VALUE, TEXT, WEEKNUM, LARGE, PERCENTILE.INC, LOOKUP, MATCH, N, T, SEQUENCE and HYPERLINK don't say what these formulas give, and the compatibility checks of `scripts/conformance/generate.ts` assume Sheetwrite's answers. G9 is empty, H9 holds the text `2`, and I9:I10 hold 1 and 2.

| Formula | Sheetwrite | Why |
|---|---|---|
| `=VALUE(G9)` | `0` | An empty cell is 0 to a function that reads a number; `=VALUE("")` is `#VALUE!`. |
| `=TEXT(G9,"0.00")` | `0.00` | The same rule; with a date code TEXT shows day 0 of 1900. |
| `=WEEKNUM(G9)` and `=WEEKNUM(0)` | `0` | Serial 0 is 1900-01-00, the Saturday before Sunday, January 1, 1900, so it falls before week 1. |
| `=WEEKNUM(0,2)` | `1` | With weeks from Monday, that Saturday is in the week of January 1. |
| `=LARGE(H9,1)` and `=PERCENTILE.INC(H9,0.5)` | `#NUM!` | Text in a reference is skipped, as it is in a range, so the array is empty. |
| `=LOOKUP(H9,{-100;60;60},{1;2;3})` | `#N/A` | The approximate search of LOOKUP, MATCH and VLOOKUP halves over the values of the key's type only, so the text `2` finds no number ([Microsoft Q&A on how the search halves](https://learn.microsoft.com/en-us/answers/questions/5222559/how-some-function-like-lookup-vlookup-match-perfor)). |
| `=LOOKUP(2,1/({1;0;1}=1),{"a";"b";"c"})` | `c` | The halving skips the error values, so the last 1 is found. |
| `=MATCH(1,{1,1,1},1)` | `3` | Among equal values the halving answers the last one. |
| `=N(I9:I10)` and `=T(I9:I10)` | `1` and empty text | N and T read the top-left cell of a range, as `=SUM(N(A1:A3))` does in Excel. |
| `=SUM(SEQUENCE(I9:I10,2))` | `2` | SEQUENCE runs once for each cell, and each element keeps only the top-left value of its own sequence, as Excel gives 1 for `=SEQUENCE(5,,{1})`. |
| `=ROWS(HYPERLINK(I9:I10,"Docs"))` | `2` | HYPERLINK runs once for each cell. |

1. Open sheet `coercion` of `excel-checks-0.8.0.xlsx`: Excel fills the "Excel shows" column when the file opens.
2. In a new workbook, type each of `=PI(1)`, `=TRUE(1)`, `=NA(1)`, `=AND()`, `=COUNTIF(1/0,">1")` and `=ROW(1)` in a cell and press Enter. Sheetwrite's formula bar refuses each with "There's a problem with this formula", and a file that holds one shows `#VALUE!`; Excel is expected to refuse each one too, with "You've entered too many arguments for this function" (or too few, for `=AND()`) or "There's a problem with this formula".

Record any row whose "Same?" is FALSE, and what Excel did in step 2.
