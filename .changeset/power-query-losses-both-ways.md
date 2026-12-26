---
"@sheetwrite/queries": minor
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Power Query import and export report more of what differs from Excel:

- A query that joins a missing query, or that has a step which can't run, exports as an error with the reason. Before, the export left out the join, so Excel showed rows that the join would have removed.
- Import names a type conversion that Excel does in another way in `losses`, as the export already did. For example, Excel reads the text `1,234.50` as a number, and Sheetwrite gives a conversion error.
