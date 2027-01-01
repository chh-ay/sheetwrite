---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

The engine reads the rows of the tables that only Excel's data model holds, straight from the model's part of the file. A damaged table costs only itself, and `store.getStoredTableStatus(id)` says why; before, one damaged table left all of them without rows. A damaged file that claims billions of rows is refused before memory is reserved for them.

**Values of large tables are no longer lost.** In a table that only the data model holds, some values could be read as blank, from about 50,000 rows on. Totals were wrong, and Excel couldn't read the data model of a file that was then saved. Now every value is read, and a part that can't be read is an error, never a blank.

**Columns of Excel's type Currency have their real values.** In a table that only the data model holds, they were read 10,000 times too large: 1.2345 became 12,345, every total over them was wrong, and a saved file could get the wrong numbers. A saved file also keeps the type Currency. Tables whose column got another type in Excel after it was loaded, which were left out with a message, are read now.

Such a workbook, once it's saved and opened again, no longer needs the XLSX add-on for these rows, and `@sheetwrite/xlsx` starts no worker for them.

**Breaking:** nothing has to be written instead, because the engine does the work itself. These are gone:

- from `@sheetwrite/core`: the add-on part `modelStore` and the types `XlsxModelStoreReader`, `DecodedStoredTable`, `DecodedStoredColumn` and `StoredColumnValues`
- from `@sheetwrite/wasm`: `setStoredTable`, `setStoredTextColumn`, `setStoredNumberColumn`, `setStoredArithmeticColumn` and `setRelationships`; `checkRelationship` replaces `relationshipStatus` and `relationshipKeyStatus`
