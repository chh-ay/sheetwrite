---
"@sheetwrite/xlsx": patch
---

A slicer or timeline cache is now named as Excel names it: after its source field, not after the slicer (`Slicer_Region`, then `Slicer_Region1`), with names already taken by kept caches skipped. A slicer imported from Excel therefore keeps its cache name when the workbook is saved again.
