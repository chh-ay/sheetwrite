---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Excel opens exported workbooks with these tables, which it refused before:

- a table whose Total Row was changed, for example with another formula, or with other text in place of "Total";
- a table with a line break in a header or in the text of its Total Row.

Workbooks with a text of more than 255 characters in a Total Row can now be imported.
