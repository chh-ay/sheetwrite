---
id: dax-hierarchies
issue: "#1446"
input: "the checks workbook, sheet `dax-hierarchies`"
result: "none; record what the Same column shows and the rows of both pivots"
---

# Hierarchies against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the table `Sales1446h` (`Year`, `Quarter`, `Month`, `Amount`), the hierarchy `Period` (Year, Quarter, Month) in F10:G10, the DAX measure in I10:J10, and Sheetwrite's model pivot of that measure by the hierarchy's levels at A18. The checks workbook has query connections, so its export keeps the data model in Sheetwrite's metadata and the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's PivotTable at Q9 with `GETPIVOTDATA` once the steps build it, and the pivot's value until then.

1. Select `Sales1446h`, then **Power Pivot › Add to Data Model**. In the Power Pivot window, select **Home › Diagram View**. In the `Sales1446h` table, select `Year`, `Quarter` and `Month` with Ctrl, right-click › **Create Hierarchy**, and name it `Period`.
2. Close the Power Pivot window. Select **Insert › PivotTable › From Data Model**. Choose **Existing Worksheet**, location `dax-hierarchies!$Q$9`, then **OK**.
3. In PivotTable Fields, right-click `Sales1446h` › **Add Measure**: name `Hier Total`, formula `SUM(Sales1446h[Amount])`.
4. Tick `Sales1446h` › `Period`, which goes to Rows, and `Hier Total`, which goes to Values.

Expected: both pivots list 2023 and 2024, then the grand total, and every Same cell is `TRUE`. Excel 16.0.20625, over the same hierarchy written by Sheetwrite with every level expanded, showed 2023 › Q1 › Feb 20 and Jan 10, Q2 › Apr 5; 2024 › Q1 › Jan 7, Q3 › Aug 4 and Jul 3; Grand Total 49.

A model with hierarchies that Sheetwrite writes as Excel's own, from a workbook without query connections, opens in Excel with the hierarchy in PivotTable Fields, and saving it in Excel keeps it, which import reads back.
