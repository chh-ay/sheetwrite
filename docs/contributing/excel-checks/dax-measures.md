---
id: dax-measures
issue: "#1446"
input: "the checks workbook, sheet `dax-measures`"
result: "none; record what the Same column shows"
---

# DAX measures against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the tables `Orders1446` (`Customer`, `Qty`, `Price`, `Note`) and `Customers1446` (`ID`, `Region`), the six DAX measures in I10:J15, and Sheetwrite's model pivot of those measures by region at A18. Sheetwrite does not write Excel's data model, so the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's data model with `CUBEVALUE` once the model exists, and the pivot's value until then.

1. Select **Data › Relationships › New**. Table: `Orders1446`, Column: `Customer`. Related Table: `Customers1446`, Related Column: `ID`. Select **OK**, then **Close**.
2. Select **Insert › PivotTable › From Data Model**, then **OK**.
3. In PivotTable Fields, right-click `Orders1446` › **Add Measure** for each measure in I10:J15: its name, and its formula after the `=`.
4. Go back to the sheet and select **Formulas › Calculate Now**.

Expected: every "Excel shows" cell holds a number from Excel's data model, and every Same cell is `TRUE`. Excel 16.0.20625 returned these values through COM: DAX Units 9, 1, 15; DAX Revenue 63, 20, 88; DAX Share 0.6, 0.066667, 1; DAX Weighted 18, 1, 24; DAX Per Region 9, 1, 15; DAX Buyers 2, 1, 4 (North, South, grand total).
