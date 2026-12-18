---
"@sheetwrite/xlsx": patch
---

Pivot tables with grouped dates open in Excel without a repair. A date field grouped into levels such as months and days was saved with each level linked to a finer one, which Excel repairs by dropping the pivot table; the levels are now linked from finer to coarser, as Excel writes them.
