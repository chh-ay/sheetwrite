---
"@sheetwrite/xlsx": patch
---

Workbooks with a hidden column of width 0, which is how Excel often saves one, open again. They were refused with "column width is invalid". The column stays hidden and has the default width when you show it.
