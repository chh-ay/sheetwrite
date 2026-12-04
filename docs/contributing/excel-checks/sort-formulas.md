---
id: sort-formulas
alias: 2
issue: "#353"
input: "`packages/xlsx/test/fixtures/excel-sort-formulas-input.xlsx`"
result: "`excel-sort-formulas-result.xlsx`"
---

# Formulas that move with a sort (#353)

1. Select A1:B5. Select **Data › Sort**. If Excel asks, choose **Continue with the current selection**.
2. Clear **My data has headers**. Sort by **Column A**, **Cell Values**, **Smallest to Largest**. Select **OK**.
3. Save as `excel-sort-formulas-result.xlsx`.

Expected:

| Row | A | B formula |
|---|---|---|
| 1 | 1 | `=$A$1+Sheet1!A3` |
| 2 | 2 | `=A1+1` |
| 3 | 3 | `=A3*10` |
| 4 | 4 | `=SUM(A4:A4)` |
| 5 | 5 | `=A5*A$1` |

D1 keeps `=A1*2` and shows 2.
