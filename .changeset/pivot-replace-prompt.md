---
"@sheetwrite/core": minor
---

A PivotTable change made in the UI (PivotTable Fields, the PivotTable dialogs, Refresh) whose output lands on cells with data asks, as Excel does, "There's already data in Sheet1!$A$3:$C$20. Do you want to replace it?" instead of showing `#SPILL!`. OK replaces the cells in the change's undo step; Cancel reverts the change. An output over another PivotTable is refused with Excel's message. Changes made through the API keep `#SPILL!`.
