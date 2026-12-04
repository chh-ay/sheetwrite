---
id: fraction-text-formats
alias: 16
issue: "#799"
input: "`test/fixtures/excel-checks/number-format-unsure.xlsx`"
result: "`number-format-unsure-excel.xlsx`"
---

# Fraction and Text formats (#799)

Sheet `Cases` holds the cases of `test/fixtures/number-format-cases.json` whose note starts with "unsure", one per row. Column A is the value, shown with the format code in column B. Column C is `TEXT(A, B)` between brackets, so leading and trailing spaces show. Column D is what Sheetwrite shows, also between brackets. Column E is `TRUE` when C and D are the same. Column F says why the case is unsure.

1. Open the file and let it calculate.
2. Write down every row whose column E is `FALSE`, with its column C.
3. Save as `number-format-unsure-excel.xlsx`.

Expected:

- Column E is `TRUE` in every row.
- Column A shows the same text as column D, without the brackets.
- Where a row differs, Excel's column C replaces the row's text in `number-format-cases.json`, and both formatters change to match it.
