---
"@sheetwrite/core": patch
---

Keys pressed on a sheet tab no longer act on the cells as well. Delete on the tab of an empty sheet removed the sheet and also cleared the active cell of the sheet that showed next. The arrow keys, Enter and Tab also moved the active cell, and Space or a character opened the cell's editor. Shortcuts such as Ctrl+Z still work there.
