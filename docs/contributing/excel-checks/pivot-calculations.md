---
id: pivot-calculations
issue: "#1484"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# PivotTable grouping, Show Values As and sort by value (#1484)

Microsoft's pages and the books that #1484 cites do not settle these PivotTable results. Check them in a new workbook with automatic grouping of dates turned on: in File › Options › Data, clear "Disable automatic grouping of Date/Time columns in PivotTables". Each step inserts a PivotTable on a new sheet from the range it names.

1. Type `Date` and `Units` in A1:B1, then `1/5/2026`, `2/10/2026` and `3/20/2026` in A2:A4 and `1`, `2`, `3` in B2:B4. Insert a PivotTable from A1:B4 and drag Date to Rows. Sheetwrite groups the dates by Months and Days, above the dates, collapsed: `Jan`, `Feb`, `Mar`. Change A3:A4 to `1/12/2026` and `1/20/2026` and refresh. Sheetwrite keeps the grouping: `Jan`, with `5-Jan`, `12-Jan` and `20-Jan` under it.
2. Type `Score` in D1 and `0`, `0.25`, `0.3`, `0.75` in D2:D5. Insert a PivotTable from D1:D5, drag Score to Rows, and group it starting at 0, ending at 1, by 0.1. Sheetwrite's items: `0-0.1`, `0.2-0.3`, `0.3-0.4`, `0.7-0.8`.
3. Type `Time` in F1 and `9:05:09` in F2. Insert a PivotTable from F1:F2, drag Time to Rows, and group it by Minutes, then by Seconds. Sheetwrite shows `:05`, then `:09`.
4. Type `Region`, `Quarter`, `Sales` in H1:J1, then `East, Q1, 10`, `East, Q2, 5`, `West, Q1, 30` and `North, Q2, 20` in H2:J5. Insert a PivotTable from H1:J5 with Region in Rows, Quarter in Columns and Sum of Sales in Values. Right-click a Q2 value and choose Sort › Sort Largest to Smallest. Sheetwrite's order: North, East, West. West has no Q2 sales, so it sorts last.
5. Insert another PivotTable from H1:J5 with the same fields, unsorted. Set Sum of Sales to Show Values As › Difference From, with base field Region and base item (previous). Sheetwrite's Q2 column: East is blank, because it is the first item; North shows `15`; West shows `-20`, because Difference From counts West's missing Q2 sales as 0.

Record the items or values Excel shows after each step.
