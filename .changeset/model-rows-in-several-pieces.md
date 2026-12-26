---
"@sheetwrite/xlsx": patch
---

Large tables that only Excel's data model holds are read with all their values. Before, some values could be read as blank, from about 50,000 rows on: totals were wrong, and after saving, Excel couldn't use the data model of the file any more. A table whose rows can't be read is now reported when the file is opened, and Excel's data model stays in the file unchanged.
