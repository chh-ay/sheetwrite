---
id: fraction-text-formats
alias: 16
issue: "#799"
input: "`test/fixtures/excel-checks/number-format-unsure.xlsx`"
result: "`number-format-unsure-excel.xlsx`"
---

# Fraction and Text formats (#799)

Sheet `Cases` holds the cases of `test/fixtures/number-format-cases.json` whose note starts with "unsure" (no Excel capture has confirmed them) or "Excel 365" (this check confirmed them in Microsoft 365 Excel, 0.8.0), one per row. Column A is the value, shown with the format code in column B. Column C is `TEXT(A, B)` between brackets, so leading and trailing spaces show. Column D is what Sheetwrite shows, also between brackets. Column E is `TRUE` when C and D are the same. Column F is the case's note.

1. Open the file and let it calculate.
2. Write down every row whose column E is `FALSE`, with its column C.
3. Save as `number-format-unsure-excel.xlsx`.

Expected:

- Column E is `TRUE` in every row.
- Column A shows the same text as column D, without the brackets.
- Where a row differs, Excel's column C replaces the row's text in `number-format-cases.json`, its note starts with "Excel 365" instead of "unsure", and both formatters change to match it.
