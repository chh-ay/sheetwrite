---
"@sheetwrite/xlsx": patch
---

A workbook that Excel saved with a data validation below its last row of data opens again. Excel does not keep a sheet's saved dimension in step with its validations, so the sheet now grows to hold each rule, as it does for conditional formats and hyperlinks. A rule that runs past the sheet limits stops at the last row or column.
