---
"@sheetwrite/xlsx": minor
---

Excel's PivotTable slicers and timelines now import as live `Sheet.slicers` when every PivotTable they filter is imported. A save writes them back as Excel slicer and timeline parts with the slicer caches' selections. A pivot's Date Filters › Between (`PivotDefinition.dateFilters`) reads from and writes to Excel's `dateBetween` filter.
