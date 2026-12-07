---
"@sheetwrite/core": patch
---

A transaction no longer gets slower as a workbook gains sheets: the store looks sheets up by ID instead of searching the sheet list.
