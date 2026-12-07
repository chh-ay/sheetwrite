---
"@sheetwrite/core": patch
---

The ribbon's checkboxes (Table Design › Table Style Options, PivotTable Design › PivotTable Style Options) and its labelled fields (Table Name, Slicer Caption, the slicer's button sizes) keep the gap between box and label that dialogs keep, instead of 1.6 px. Conditional Formatting's rule dialogs (Greater Than, Between, Text That Contains and the others) set their prompt apart from the value boxes, as Create Table does.

A dialog's tabs wrap a label longer than their column between words, and no tab is narrower than its longest word, so on a phone PivotTable Options' "Layout & Format" and "Totals & Filters" no longer run into each other.
