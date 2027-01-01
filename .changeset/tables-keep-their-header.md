---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A table stays when its last rows are deleted by several people, each of whom deleted only some of them. It keeps its header, its name and its pivot tables, and the document opens again. Before, the table disappeared, and a saved document with a pivot table over it couldn't be opened any more.

- A formula such as `=SUM(Sales[Amount])` keeps the table's name. It shows `#REF!` while the table has no row, and its result again with the next one.
- Every table in Excel has a row for data, so an XLSX file gives it the empty row below the header. If that row isn't empty, or the table has a totals row, the table is left out of the file, and a warning names it.
- A document with a pivot table whose source table is gone opens now, and the pivot table shows that it has no source.
- Undoing the deletion of a whole table also gives a pivot table on the same sheet its source back.
