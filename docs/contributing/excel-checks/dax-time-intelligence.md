---
id: dax-time-intelligence
issue: "#1446"
input: "the checks workbook, sheet `dax-time-intelligence`"
result: "none; record what the Same column shows"
---

# Time intelligence against Excel's data model (#1446)

Excel for Windows only; on a Mac, skip it. The sheet has the tables `Sales1446t` (`Date`, `Amount`) in A9:B20 and `Dates1446t` (`Date`, `Year`, every day of 2025 and 2026) from X9, the five DAX measures in I10:J14, and Sheetwrite's model pivot of those measures by year at A23. The checks workbook has query connections, so its export keeps the data model in Sheetwrite's metadata and the pivot arrives as plain values. Each "Excel shows" cell reads the measure from Excel's PivotTable at Q9 with `GETPIVOTDATA` once the steps build it, and the pivot's value until then.

1. Select **Data › Relationships › New**. Table: `Sales1446t`, Column: `Date`. Related Table: `Dates1446t`, Related Column: `Date`. Select **OK**, then **Close**.
2. Select **Insert › PivotTable › From Data Model**. Choose **Existing Worksheet**, location `dax-time-intelligence!$Q$9`, then **OK**.
3. In PivotTable Fields, right-click `Sales1446t` › **Add Measure** for each measure in I10:J14, in order: its name, and its formula after the `=`.
4. Tick `Dates1446t` › `Year`, which goes to Rows, and the five measures, which go to Values.

Expected: every "Excel shows" cell holds a number from Excel's data model, where a blank measure reads as `0`, and every Same cell is `TRUE`. Excel 16.0.20625 returned these values through COM (2025, 2026, grand total): DAX Sales 38, 37, 75; DAX YTD 38, 37, 37; DAX LY blank, 38, 38; DAX Fiscal YTD 5, 8, 8; DAX Month Ago 37, 38, 75. Following these steps through COM on that Excel, every Same cell was `TRUE`.
