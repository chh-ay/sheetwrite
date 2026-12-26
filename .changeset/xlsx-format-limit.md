---
"@sheetwrite/xlsx": patch
"@sheetwrite/wasm": patch
---

Excel can open every workbook that is saved here, however many formats it has.

- Excel refuses a file with more than 206 number formats of its own. Of a workbook with more, 206 are kept, and the other cells show their value in a similar format of Excel: a date stays a date, a percentage a percentage. A warning says how many number formats that concerns. Before, Excel couldn't open such a file.
- A cell whose file gives it the second fill of the list shows gray dots, as in Excel; before, it had no fill.
