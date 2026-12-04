---
id: coercion
alias: 25
issue: "none"
input: "sheet `coercion` of `excel-checks-0.7.0.xlsx`, then a new workbook"
result: "`excel-checks-0.7.0-excel.xlsx`; record whether Excel refuses each formula of step 2"
---

# Coercion the function pages don't state

Microsoft's pages for VALUE, TEXT, WEEKNUM, LARGE, PERCENTILE.INC, LOOKUP, N and T don't say what these formulas give, and the compatibility checks of `scripts/conformance/generate.ts` assume Sheetwrite's answers. G9 is empty, H9 holds the text `2`, and I9:I10 hold 1 and 2.

| Formula | Sheetwrite | Why |
|---|---|---|
| `=VALUE(G9)` | `0` | An empty cell is 0 to a function that reads a number; `=VALUE("")` is `#VALUE!`. |
| `=TEXT(G9,"0.00")` | `0.00` | The same rule; with a date code TEXT shows day 0 of 1900. |
| `=WEEKNUM(G9)` and `=WEEKNUM(0)` | `0` | Serial 0 is 1900-01-00, the Saturday before Sunday, January 1, 1900, so it falls before week 1. |
| `=WEEKNUM(0,2)` | `1` | With weeks from Monday, that Saturday is in the week of January 1. |
| `=LARGE(H9,1)` and `=PERCENTILE.INC(H9,0.5)` | `#NUM!` | Text in a reference is skipped, as it is in a range, so the array is empty. |
| `=LOOKUP(H9,{-100;60;60},{1;2;3})` | `2` | Sheetwrite ranks text after every number, so its search for the text `2` settles on a 60, in the second row. Excel may give `#N/A` instead, if its LOOKUP matches only values of the lookup value's type. |
| `=N(I9:I10)` and `=T(I9:I10)` | `#VALUE!` | N and T take one value; Sheetwrite neither lifts them over a range nor reads its first cell. Excel may give the first cell's result instead (`1` and empty text). |

1. Open sheet `coercion` of `excel-checks-0.7.0.xlsx`: Excel fills the "Excel shows" column when the file opens.
2. In a new workbook, type each of `=PI(1)`, `=TRUE(1)`, `=NA(1)` and `=AND()` in a cell and press Enter. Sheetwrite's formula bar flags each call and the cell shows `#VALUE!`; Excel is expected to refuse the formula with "You've entered too many arguments for this function" (or too few, for `=AND()`).

Record any row whose "Same?" is FALSE, and what Excel did in step 2.
