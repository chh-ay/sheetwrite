---
"@sheetwrite/xlsx": patch
---

Importing a workbook from Excel whose PivotTable slicer or timeline sits below or to the right of the sheet's last cell no longer fails with "Slicers must sit on a worksheet…". This often happens beside a pivot, because the pivot's rendered cells are read as its saved output. The sheet now grows to hold each slicer's anchor cell, as it already does for charts. Import also no longer warns that it dropped slicers and timelines it read as live ones.
