---
id: dax-userelationship
issue: "#1446"
input: "the checks workbook, sheet `dax-userelationship`"
result: "none; record what the Same column shows"
---

# USERELATIONSHIP against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the tables `Orders1446u` (`OrderDay`, `ShipDay`, `Amount`) and `Days1446u` (`Day`, `Week`), the three DAX measures in I10:J12, and Sheetwrite's model pivot of those measures by week at A18. Orders relate to days by order day, and by ship day through an inactive relationship that two of the measures turn on with `USERELATIONSHIP`. The checks workbook has query connections, so its export keeps the data model in Sheetwrite's metadata and the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's PivotTable at Q9 with `GETPIVOTDATA` once the steps build it, and the pivot's value until then.

1. Select **Data › Relationships › New**. Table: `Orders1446u`, Column: `OrderDay`. Related Table: `Days1446u`, Related Column: `Day`. Select **OK**.
2. Select **New** again. Table: `Orders1446u`, Column: `ShipDay`. Related Table: `Days1446u`, Related Column: `Day`. Select **OK**. The list shows it as not active; if it shows Active, select it and **Deactivate**. Select **Close**.
3. Select **Insert › PivotTable › From Data Model**. Choose **Existing Worksheet**, location `dax-userelationship!$Q$9`, then **OK**.
4. In PivotTable Fields, right-click `Orders1446u` › **Add Measure** for each measure in I10:J12: its name, and its formula after the `=`.
5. Tick `Days1446u` › `Week`, which goes to Rows, and the three measures, which go to Values.

Expected: every "Excel shows" cell holds a number from Excel's data model, and every Same cell is `TRUE`. Excel 16.0.20625 returned these values through COM: DAX Ordered 42, 101, 143; DAX Shipped 35, 8, 143; DAX Shipped Count 3, 2, 6 (week 1, week 2, grand total).
