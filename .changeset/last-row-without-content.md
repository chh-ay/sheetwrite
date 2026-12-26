---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

XLSX files open when they name the sheet's last row and last column without content there. LibreOffice writes such a file after you delete a row and a column in a workbook from Excel; the import refused it with `maxLogicalCellsPerSheet`. A rule or a list on a whole column, together with a format or width for all columns, opens too.

A sheet with all 1,048,576 rows has room for 4,095 columns. Widths, formats and rules of empty cells past that are left out, and `onWarning` says so. Protected ranges keep their place before all of these; if one still needs more cells than a sheet has, `onWarning` names it.
