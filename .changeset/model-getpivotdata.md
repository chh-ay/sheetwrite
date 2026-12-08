---
"@sheetwrite/xlsx": minor
---

XLSX export spells a `GETPIVOTDATA` over a model pivot written as a PivotTable in Excel's model names (`"[Measures].[Total]"`, `"[Products].[Category].&[Fruit]"`), which Excel's model PivotTable takes instead of captions, and import spells it back in captions. A model pivot with one row field is written with the items of its output, so Excel's `GETPIVOTDATA` reads it as soon as the file opens.
