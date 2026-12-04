---
"@sheetwrite/core": patch
---

Data › Custom Sort opens Excel's modal Sort dialog instead of the Sort side panel: Add Level, Delete Level, Copy Level, Options… and "My data has headers" over a table of levels (Sort by, then Then by; Column, Sort On and Order). A new level starts with no column, as in Excel; a number column sorts Smallest to Largest and a date column Oldest to Newest. OK sorts the selection or the current region as one undoable step, and Cancel or Escape closes the dialog and gives the grid its focus back. The engine sorts by cell value, without case and top to bottom, so Sort On offers Cell Values only and Options… has no Case sensitive or Orientation choice; it holds "Sort view only" instead. The panel's Range box is gone, as Excel's dialog has none: select the range before opening the dialog.
