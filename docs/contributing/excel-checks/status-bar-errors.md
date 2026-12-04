---
id: status-bar-errors
alias: 22
issue: "#1438"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The status bar with an error value in the selection (#1438)

Microsoft's pages do not say what the status bar shows when a selected cell holds an error value. Excel users report that Sum and Average go and only the counts stay ([Professor Excel](https://professor-excel.com/status-bar-shows-wrong-result/), reason 3). Sheetwrite shows only Count then. Check in a new workbook, with Count, Numerical Count, Average, Sum, Minimum and Maximum turned on in the status bar's menu:

1. Type `4` in A1, `=1/0` in A2 and `8` in A3, and select A1:A3. Sheetwrite: `Count: 3`, and no Average or Sum.
2. Type `#N/A` in A2 and select A1:A3 again. Sheetwrite treats a typed `#N/A` as an error value (#1460): `Count: 3`, and no Average or Sum.
3. Type `=NA()` in A2 and select A1:A3 again. Sheetwrite: `Count: 3`, and no Average or Sum.

Record every total the status bar shows after each step.
