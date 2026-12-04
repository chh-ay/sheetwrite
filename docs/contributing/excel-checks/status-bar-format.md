---
id: status-bar-format
alias: 21
issue: "#1438"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The number format of the status bar's Average and Sum (#1438)

Microsoft's pages do not say which number format the status bar uses. Excel users report that it is the active cell's ([Microsoft Tech Community](https://techcommunity.microsoft.com/discussions/excelgeneral/excel-status-bar-sum-bug/3754855)), and that when every selected cell has one format the status bar uses it ([Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5176712/set-display-format-of-sum-of-selected-cells-excel)). Sheetwrite uses the active cell's format, General when it has none, and counts dates as numbers. Check in a new workbook:

1. Type `Revenue` in A1, `1234.5` in A2 and `99.25` in A3, and format A2:A3 as Currency. Select A1:A3 from A1. Sheetwrite: `Average: 666.875` and `Sum: 1333.75`.
2. Select A3:A1 from A3. Sheetwrite: `Average: $666.88` and `Sum: $1,333.75`.
3. Type `1/2/2026` in C1 and `10` in D1. Select C1:D1 from C1. Sheetwrite: `Average: 1/6/1963` and `Sum: 1/12/2026`. Select D1:C1 from D1. Sheetwrite: `Average: 23017` and `Sum: 46034`.

Record Average and Sum after each step.
