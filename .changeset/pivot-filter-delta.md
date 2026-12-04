---
"@sheetwrite/core": patch
"@sheetwrite/formulas": patch
---

A change to a pivot's filters alone, such as a slicer click, updates the pivot in place: the engine moves only the source rows that the new keep-lists, date filters or label filters add or drop, instead of grouping every source row again. When the change moves more than a quarter of the rows, a rebuild costs less, so the pivot is rebuilt as before. On 100,000 source rows, a slicer click that keeps the next of ten items takes about a third of the time it took.

Pivots take Excel's Date Filters › Between as `PivotDefinition.dateFilters`: each `PivotDateFilter` keeps the source rows whose field holds a date from `start` through `end`, whole days, on any source field. Clear Filter From and the filter glyph of a field button include it.
