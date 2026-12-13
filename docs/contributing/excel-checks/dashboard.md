---
id: dashboard
alias: 14
issue: "#231"
input: "`test/fixtures/excel-checks/dashboard-sheetwrite-export.xlsx`"
result: "none; record what Excel shows"
---

# A dashboard in Excel (#231)

Sheet `Dashboard` is a Sheetwrite dashboard: the model pivot `Revenue by region`, a `Region` slicer that keeps East, North and West, a KPI card of `Revenue`, and a PivotChart of `Revenue`. The export wrote it as a worksheet of the items' current values and a native column chart that reads the pivot item's cells, and warned "Dashboard sheets were written as worksheets of their current values and charts; they are interactive only in Sheetwrite".

1. Open the file and select sheet `Dashboard`.
2. Write down A1:D6, F1:F4 and H1:H2.
3. Select the chart. Write down its title, its categories and its bar heights, and whether **Chart Design › Select Data** shows a range or no range.

Expected:

- Excel opens the file without a repair message.
- A1 is `Revenue by region`. A3:D5 list East 180, 180, 27%; North 190, 190, 29%; West 190, 190, 29%. Row 6 is `Total` 560, 560, 85%. The share total is not 100% because `ALL` removes the slicer's region filter too, as in DAX.
- F1 is `Region`, and F2:F4 list East, North and West.
- H1 is `Revenue` and H2 is 560.
- The chart draws three columns, East 180, North 190 and West 190, titled `Revenue by region`. Select Data shows the series `Revenue` with the values `='Dashboard'!$C$3:$C$5` and the axis labels `='Dashboard'!$A$3:$A$5`.
