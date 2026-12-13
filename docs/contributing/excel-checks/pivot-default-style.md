---
id: pivot-default-style
alias: 24
issue: "#1462"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The default PivotTable style (#1462)

Sheetwrite draws every pivot in `PivotStyleLight16` and takes it to be Excel's default for a new PivotTable ([Design the layout and format of a PivotTable](https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80)). Its fills are Accent 1 Lighter 80 % (`#dae3f3` on white), its lines Accent 1 Lighter 40 % (`#8faadc`), and each compact row field is indented one level. Check in a new workbook:

1. Type `Date`, `Region`, `Units` in A1:C1 and the rows `2025-01-01, East, 1`, `2025-01-01, West, 2` and `2025-02-01, East, 3` under them. Insert a PivotTable of A1:C4 at E1 with Date and Region in Rows and Sum of Units in Values.
2. On PivotTable Design, hover the highlighted style in the gallery. Sheetwrite: `Light Blue, Pivot Style Light 16`, with Row Headers and Column Headers checked and both Banded options clear.
3. Write down the fill and border colours of the header row and the Grand Total row, which rows are bold, and the indent of the Region labels (Format Cells › Alignment › Indent). Sheetwrite: header row and Grand Total row filled `#dae3f3`, a `#8faadc` line under the header row and over the Grand Total row; the date rows and Grand Total bold; the Region labels one level in.

Record what Excel shows after each step.
