---
"@sheetwrite/xlsx": patch
---

XLSX import reads the relationships of an Excel data model whose tables Excel added to the model through hidden `_xlcn.` names, as Excel 365 does, and no longer reports those names as dropped. When Excel saved a Sheetwrite file, the relationships made in Excel join the ones in Sheetwrite's metadata, instead of being ignored, and a saved relationship that Excel deleted between two of its model tables is gone.
