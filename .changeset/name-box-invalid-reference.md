---
"@sheetwrite/core": patch
---

The name box works with defined names as Excel's does: a defined name selects the range it refers to, a table name selects the table's data rows, and a new valid name is defined for the selection as one undo step. Text it can't use shows "Reference isn't valid." in an alert that screen readers announce, as in Excel, and after OK the name box keeps the keys with your text selected. The Keyboard shortcuts panel shows "No command matches…" centred in the table's place, not at the top of an empty panel.
