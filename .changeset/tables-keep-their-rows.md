---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

- **A saved workbook that couldn't be opened again:** deleting rows could take a table's header or totals row, while the table still claimed to have both. With one row left, the file was refused on opening. Rows of a table now follow Excel's rules, and files saved in that state open again: the setting that can't be true is dropped, and `validateWorkbookSnapshot` lists it in `repairs`. Development builds report a workbook that couldn't be opened as it was saved.
- **Deleting rows of a table, as in Excel:** the header row goes only together with the whole table. Without its totals row, a table goes on without totals. A table that would lose all of its data keeps one empty row.
- **Moving rows in a table, as in Excel:** they trade places among the rows of data. Moving the header, the totals or a data row out of the table is refused. The table keeps its size, and undo works.
- **Merged cells:** moving some of a merged cell's rows or columns is refused, as in Excel. Before, it could throw "Merged regions may not overlap". A row or column that lands inside a merged cell takes it apart.
- **Rows that someone else deleted or moved are never refused for these reasons.** If their edit cuts through a table or merged cell that you just made, the table goes on with the rows that stayed, and the merged cell is taken apart.
