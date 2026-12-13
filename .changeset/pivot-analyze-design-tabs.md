---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
---

Add Excel's PivotTable Analyze and Design tabs, which show while the active cell is in a pivot. Analyze has PivotTable Name and Options, Field Settings, Refresh and Refresh All, Change Data Source, Clear All and Clear Filters, Select (Labels and Values, Values, Labels, Entire PivotTable), Move PivotTable, PivotChart, Recommended PivotTables and Field List. Design has Subtotals, Grand Totals, Report Layout (compact and tabular form), the PivotTable Style Options and the PivotTable Styles gallery. Add Excel's Value Field Settings (Custom Name, which refuses a source field's name as Excel does, Summarize Values By and Number Format through Format Cells), PivotTable Options, Change PivotTable Data Source, Move PivotTable and Recommended PivotTables (also on Insert › Tables). Data › Refresh All also refreshes pivots. New `PivotDefinition` options `autofitColumns` (Excel's "Autofit column widths on update", on by default) and `preserveFormatting` ("Preserve cell formatting on update"), kept in XLSX as `useAutoFormatting` and `preserveFormatting`. The Recommended PivotTables preview is styled by the new stylesheet part `styles/pivot-dialogs.css`.
