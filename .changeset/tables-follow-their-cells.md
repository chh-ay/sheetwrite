---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Tables follow inserted, deleted and moved rows and columns as in Excel:

- A row from elsewhere can be moved into a table. It was refused.
- `removeRows` refuses to delete all rows of data of a table and keep the rest. The grid's own Delete still leaves one empty row, as Excel does.
- A column inserted into a table gets the next name after the header to its left, as in Excel: `Tuesday` after `Monday`, `2nd place` after `1st place`, `Q1` after `Q4`. After any other header it is called `Column1`, `Column2` and so on. Before, it had the name of the sheet's column.
- Undo brings back formulas such as `=ROWS(Sales[#Totals])` after a table without a totals row was deleted. They stayed `#REF!`.
- A saved workbook with a table that has no row for data opens without that table. Its cells stay, and the console names the table.
- Cells in a table can't be merged, as in Excel. A file with merged cells on a table opens with the cells split, and the import report names them. If someone else makes a table on cells you merged, they are split, and a message says so.
