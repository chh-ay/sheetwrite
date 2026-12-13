---
"@sheetwrite/core": patch
---

Add Insert › Tables › Table and `grid.actions.createTable()`: Excel's Create Table dialog over the current region, with "My table has headers", which makes the range a workbook table (Table1, Table2…) with Excel's default style as one undoable step and refuses a range that overlaps another table. Ctrl+L and Ctrl+T (Ctrl+T and ⌘T on a Mac) open it; the Keyboard shortcuts panel strikes through the keys the browser keeps, such as Ctrl+T in Chrome, Edge and Firefox and Ctrl+L in WebKit browsers, with the reason.
