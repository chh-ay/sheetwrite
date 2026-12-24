---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Tables follow inserted, deleted and moved rows and columns as in Excel:

- A row from elsewhere can be moved into a table. It was refused.
- `removeRows` refuses to delete all rows of data of a table and keep the rest. The grid's own Delete still leaves one empty row, as Excel does.
- A column inserted into a table is called `Column1`, `Column2` and so on, instead of having the name of the sheet's column.
- Undo brings back formulas such as `=ROWS(Sales[#Totals])` after a table without a totals row was deleted. They stayed `#REF!`.
- A saved workbook with a table that has no row for data opens without that table. Its cells stay, and the console names the table.
