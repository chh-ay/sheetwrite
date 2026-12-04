---
id: sort-range
alias: 5
issue: "#353"
input: "`test/fixtures/excel-checks/sort-range-input.xlsx`"
result: "`sort-range-excel.xlsx`"
---

# A range sorted in Excel (#353)

1. Select A1:B5. Select **Data › Sort**. Keep **My data has headers** selected.
2. Sort by `Name`, **Cell Values**, **A to Z**. Select **OK**.
3. Save as `sort-range-excel.xlsx`.

Expected: the rows are apple, fig, kiwi, pear, under the header row. After import, Sheetwrite keeps this order and applies no view sort, and an export writes Excel's sort state back.
