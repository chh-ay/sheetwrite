---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": patch
---

XLSX import and export keep a pivot's grouped fields, Show Values As, calculated fields and sorts by value as a native PivotTable, so a file from Excel opens with the same pivot and saves back as one. Date groupings (years, quarters, months, days, runs of days, hours, minutes, seconds) and number ranges are written as Excel's `fieldGroup` with `rangePr` and its items; a grouping that names its source field is that field's own, as Excel's Group Field makes it. Group Selections are written with `discretePr`. Show Values As uses `showDataAs` with its base field and base item, (previous) and (next) included, and Excel 2010's calculations (% of Parent Row, Column or Total, % Running Total In and the ranks) an `x14:dataField`. Calculated fields are cache fields with a `formula`, and a sort by value an `autoSortScope` that names the value field and the item it sorts in. Pivots the reader could not map before for these reasons now import as definitions; a pivot whose grouped items Excel lists in a manual order still stays an opaque part.
