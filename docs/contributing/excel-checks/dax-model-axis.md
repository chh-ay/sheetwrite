---
id: dax-model-axis
issue: "#1446"
input: "the checks workbook, sheet `dax-model-axis`"
result: "none; record what the Same column shows and the rows of both pivots"
---

# Model pivot items against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the tables `Sales1446a` (`Customer`, `Qty`) and `Customers1446a` (`ID`, `Region`), the two DAX measures in I10:J11, and Sheetwrite's model pivot of those measures by region at A18. Customer `c4` (West) has no sales, and the sale of `c9` matches no customer. The checks workbook has query connections, so its export keeps the data model in Sheetwrite's metadata and the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's PivotTable at Q9 with `GETPIVOTDATA` once the steps build it, and the pivot's value until then.

1. Select **Data › Relationships › New**. Table: `Sales1446a`, Column: `Customer`. Related Table: `Customers1446a`, Related Column: `ID`. Select **OK**, then **Close**.
2. Select **Insert › PivotTable › From Data Model**. Choose **Existing Worksheet**, location `dax-model-axis!$Q$9`, then **OK**.
3. In PivotTable Fields, right-click `Sales1446a` › **Add Measure** for each measure in I10:J11: its name, and its formula after the `=`.
4. Tick `Customers1446a` › `Region`, which goes to Rows, and the two measures, which go to Values.

Expected: both pivots list North, South, West and (blank), then the grand total, and every Same cell is `TRUE`. Excel 16.0.20625 showed, for Axis Units and Axis Clients: North 9 and 2, South 1 and 1, West blank and 1, (blank) 5 and blank, Grand Total 15 and 4.
