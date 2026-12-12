---
"@sheetwrite/xlsx": patch
---

Saved queries in an exported XLSX file are listed in Excel's Queries & Connections. Before, Excel refreshed the query and its output table but did not list the query, so it could not be edited or reloaded from that pane: the Power Query permissions written with it carried an empty workbook group, which Excel does not accept. They are now written as Excel writes them.
