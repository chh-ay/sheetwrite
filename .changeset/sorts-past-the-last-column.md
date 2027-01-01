---
"@sheetwrite/core": patch
---

Sorting whole rows, the whole sheet or any selection that reaches past the sheet's last column now sorts the rows. Before, nothing happened and no message said why. In a sheet with a data source, the sort no longer waits for columns that the sheet doesn't have.
