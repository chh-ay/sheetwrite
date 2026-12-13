---
"@sheetwrite/xlsx": patch
---

Open a workbook whose frozen panes reach past its data, such as an empty sheet with its top two rows frozen, instead of refusing it. When a sheet has a view for more than one workbook window, the view of Excel's first window is the one read.
