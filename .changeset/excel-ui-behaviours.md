---
"@sheetwrite/core": patch
---

Ribbon, split panes, table filters, fills and chart presets follow Excel:

- KeyTips: Decrease Indent is 5 and Increase Indent 6, Insert › Link is I2, and the collapsed Clipboard and Cells groups are ZL and ZC.
- The Sort dialog's message for a column sorted twice reads as Excel's: "Qty is being sorted by values more than once.  Delete the duplicate sort criteria and try again."
- Split panes: the wheel scrolls the active pane wherever the pointer is; View › Split over frozen panes only unfreezes them; a zoom moves the bars with the cells, so the top and left panes keep their rows and columns.
- Tables: Table Design › Filter Button off hides the buttons and keeps the filter (saved as Excel's `hiddenButton`); Create Table over a filtered range keeps the filter as the table's own; Data › Filter is greyed out and does nothing over a table and cells beside it; Data › Filter in a table without a header row brings the header row back with its buttons.
- Fill: Fill Without Formatting copies the source's data validation with the values, and Fill Formatting Only keeps the cells' own rules.
- Chart Design: Quick Layout and Chart Styles set what Excel's do for each kind, with 10 layouts for bar charts and 8 for area charts.
