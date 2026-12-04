---
"@sheetwrite/core": patch
"@sheetwrite/formulas": patch
---

Insert › PivotTable works like Excel's Create PivotTable dialog. With one cell selected, the source is the current region around it (the block Ctrl+A selects), not the single cell. The dialog shows that source in a Table/Range box that you can edit: a table name or a range such as `Sheet1!$A$1:$D$20`. It also offers "Use this workbook's Data Model" and "Add this data to the Data Model". A new sheet for the pivot goes to the left of the active sheet. Inserting a second pivot on a dashboard works again; dashboard pivots write no cells, so they never collide. A pivot placed on another pivot's output is refused with Excel's "A PivotTable report cannot overlap another PivotTable report." A pivot with no fields shows Excel's box with its name and "To build a report, choose fields from the PivotTable Field List". When a pivot's output needs more rows or columns than its sheet has, the sheet grows to fit, in the same undo step, instead of showing #SPILL!. The full engine's new `pivotExtents` export reports the size each pivot's output needs.
