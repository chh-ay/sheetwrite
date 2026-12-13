---
id: dax-calculated-columns
issue: "#1446"
input: "the checks workbook, sheet `dax-calculated-columns`"
result: "none; record what the Same column shows and the rows of both pivots"
---

# Calculated columns against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the table `Orders1446c` (`Customer`, `Qty`, `Price`), its two calculated columns in E10:F11, the two DAX measures in I10:J11, and Sheetwrite's model pivot of those measures by the calculated column `Size` at A18. The checks workbook has query connections, so its export keeps the data model in Sheetwrite's metadata and the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's PivotTable at Q9 with `GETPIVOTDATA` once the steps build it, and the pivot's value until then.

1. Select `Orders1446c`, then **Power Pivot › Add to Data Model**. In the Power Pivot window, on the `Orders1446c` tab, double-click **Add Column** for each column in E10:F11: type its name, then its formula, with the `=`, in the formula bar.
2. Close the Power Pivot window. Select **Insert › PivotTable › From Data Model**. Choose **Existing Worksheet**, location `dax-calculated-columns!$Q$9`, then **OK**.
3. In PivotTable Fields, right-click `Orders1446c` › **Add Measure** for each measure in I10:J11: its name, and its formula after the `=`.
4. Tick `Orders1446c` › `Size`, which goes to Rows, and the two measures, which go to Values.

Expected: both pivots list big and small, then the grand total, and every Same cell is `TRUE`. Excel 16.0.20625 calculated `Revenue` as 20, 20, 15, 28 and 5 and `Size` as small, small, big, big and big, and showed, for Calc Units and Calc Takings: big 12 and 48, small 3 and 40, Grand Total 15 and 88.

A model with calculated columns that Sheetwrite writes as Excel's own, from a workbook without query connections, opens in Excel with the same columns: refreshing the model in Excel calculates the same values, and saving it in Excel keeps the formulas, which import reads back.
