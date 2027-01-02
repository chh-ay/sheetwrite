---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A workbook in which a formula calls a defined name that is spelled like a function, such as a `LAMBDA` named `Sum`, opens with its result. Excel writes that call as `_xludf.Sum(3)`, and the cell showed `#NAME?`. Now the formula reads `=[0]!Sum(3)`.
