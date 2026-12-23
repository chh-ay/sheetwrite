---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

`.xlsx` files with charts open faster, most of all large ones: each chart is now checked by itself, not together with every column of the workbook. In a workbook with a dashboard, the charts on worksheets are now editable. Before, they were only kept in the file.
