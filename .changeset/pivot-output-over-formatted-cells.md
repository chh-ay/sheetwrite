---
"@sheetwrite/xlsx": patch
---

An XLSX export no longer makes Excel repair a worksheet where a pivot that stays in Sheetwrite metadata, such as a model pivot, writes its values as cells over formatted empty cells. The export wrote each such cell twice, once with its format and once with the pivot's value, and Excel's repair removed the second record ("Removed Records: Cell information"), so the pivot showed labels without values. Each cell is now written once: the pivot's value with the cell's format, under the value field's number format when it has one, as the grid shows it.
