---
id: sort-table
alias: 4
issue: "#353"
input: "`test/fixtures/excel-checks/sort-table-sheetwrite.xlsx`"
result: "none; record what Excel shows"
---

# A table sorted in Sheetwrite opens sorted (#353)

Sheetwrite sorted the body of table `Fruit` by `Qty`, largest first, and exported the file.

1. Open the file.
2. Open **Data › Sort** with a cell of the table selected.

Expected:

- Excel opens the file without a repair message.
- The rows are kiwi 5, pear 3, fig 2, apple 1.
- The filter button on `Qty` shows a descending sort.
- The Sort dialog shows one level: `Qty`, **Cell Values**, **Largest to Smallest**.
