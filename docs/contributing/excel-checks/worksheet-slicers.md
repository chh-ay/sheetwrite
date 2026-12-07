---
id: worksheet-slicers
issue: "#1475"
input: "a workbook with two PivotTables of one source, a slicer and a timeline"
result: "`worksheet-slicers-excel.xlsx`"
---

# Worksheet slicers and timelines (#1475)

Microsoft documents what a slicer shows and which PivotTables it may filter ([Use slicers to filter data](https://support.microsoft.com/en-us/excel/get-started/use-slicers-to-filter-data)), and what a timeline filters ([Create a PivotTable timeline to filter dates](https://support.microsoft.com/en-us/excel/create-a-pivottable-timeline-to-filter-dates)). It does not document how the selection relates to the PivotTables' own filters, so these steps check the behaviour Sheetwrite copies.

1. In Excel, make a table of orders with Region, Segment, Order Date (dates over two years) and Amount. Insert two PivotTables of it on one sheet: Amount by Region, and Amount by Segment.
2. Select the first PivotTable and insert a slicer for Segment and a timeline for Order Date. In the slicer's Report Connections, check the second PivotTable too.
3. Click Retail in the slicer. Expected: both PivotTables show Retail only, and the Segment field of each shows the filter glyph; its dropdown lists Retail as the one item checked. In the second PivotTable's Segment dropdown, check Online too. Expected: the slicer shows Online and Retail selected.
4. Hold Ctrl and click Online in the slicer. Expected: Retail alone stays selected. Press Alt+C with the slicer selected. Expected: Clear Filter, every item selected.
5. Drag across three months in the timeline. Expected: the label above the band names the first and the last month, and each PivotTable keeps the orders of those months only, by a Date Filter on Order Date.
6. Select Retail again, then open Report Connections and clear the second PivotTable. Expected: the second PivotTable loses the Segment filter. Record whether it does.
7. Select the slicer and press Delete. Expected: the first PivotTable keeps the Retail filter. Record whether it does.
8. Save as `worksheet-slicers-excel.xlsx`.
