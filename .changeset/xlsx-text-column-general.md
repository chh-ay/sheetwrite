---
"@sheetwrite/xlsx": patch
---

XLSX export no longer gives every `text` column Excel's Text format `@`. In Excel that format turns everything typed into the column into text, formulas too, so typing `=SUM(A1:A3)` into an empty cell of an exported sheet stayed text. A column now gets `@` only when its number format is `@`; a `text` column is General in Excel, and Sheetwrite's metadata in the file keeps its type.
