---
"@sheetwrite/core": patch
---

Insert › Chart with the active cell in a pivot now adds a PivotChart of that pivot, as Excel does, instead of a chart of the selected cells. A chart of a pivot's cells plotted the grand total row as a point and dropped a month whenever a filter removed a row; a PivotChart plots every item the pivot keeps and never a subtotal or grand total. A PivotChart over a pivot with one value field names each series by its column items, such as "Americas", as Excel's legend does, without the value caption. The analysis showcase's chart is now a PivotChart.
