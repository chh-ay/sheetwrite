---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A workbook opens and exports with the same text in a table's header cell and in its column's name. In 0.8.1, typing over a header changed only the cell, and Excel called the exported file damaged. The column takes the cell's text now, formulas follow, and the import warnings name each column. An empty header cell gets the column's name. Formulas such as `=[@Units]*2` in files from 0.8.1 work again, too.
