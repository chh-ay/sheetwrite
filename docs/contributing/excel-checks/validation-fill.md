---
id: validation-fill
alias: 19
issue: "#926"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Data validation that a fill copies (#926)

Excel's pages say a fill copies cells with their formats; they do not say which Auto Fill Options choice keeps a cell's validation. Check in a new workbook:

1. Type `Apple` in A1 and give A1 a list rule (`Apple,Pear`) with **Data › Data Validation**. Give A2 a list rule (`X,Y`).
2. Drag A1's fill handle down to A3. Sheetwrite: A1:A3 have the `Apple,Pear` rule, and A2 holds `Apple` although its old rule refused it.
3. Open **Auto Fill Options › Fill Without Formatting**. Sheetwrite: A2 keeps the `Apple,Pear` rule, with `Apple` in it.
4. Open **Auto Fill Options › Fill Formatting Only**. Sheetwrite: A2:A3 have their old values and their old rules (`X,Y` on A2, none on A3).
5. Type `5` in C1 and give C1 a Custom rule `=C1>D1`. Drag C1's fill handle down to C3, then open C3's rule. Sheetwrite: it reads `=C3>D3`.

Record the rule over each cell after each step.
