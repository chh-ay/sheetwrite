---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A workbook whose table header was typed over in 0.8.1 is repaired when it opens. 0.8.1 changed only the cell, and Excel called the exported file damaged. The column takes the cell's text now, formulas follow, and a warning names each column. An empty header cell gets the column's name. Formulas such as `=[@Units]*2` in files from 0.8.1 work again, too.
