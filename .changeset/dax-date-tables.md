---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Tables can be marked as date tables, as with Excel's Mark as Date Table: in the data model panel, pick a table's date column, or call `store.setDateTable({ table, column })` and `store.removeDateTable(table)`. A filter on a date table's date column, such as the dates `TOTALYTD` computes, replaces every other filter on that table, so a month on the rows no longer cuts a year to date down to that month. As in Excel, a table related to the facts by a column of dates acts as a date table without a mark, and a table related by another key, such as a whole-number `DateKey`, acts as one only when marked. The mark is undoable, synced and kept in version history. XLSX export writes it into Excel's data model, where Excel opens the table marked, and import reads Excel's marks.
