---
"@sheetwrite/core": patch
"@sheetwrite/formulas": patch
---

A change to a pivot's filters alone, such as a slicer click, no longer rebuilds the pivot from the start. The engine tests the new keep-lists, date filters and label filters once per source row; when few rows change, as when a Ctrl+click in a slicer brings one item back, only those rows leave or enter their groups. When moving them would cost more than grouping the rows that are left, the pivot is grouped again from that same pass. A pivot whose filters keep fewer than a quarter of its source rows, as after a click that keeps one item, is built again as before, which costs less than the pass.

Pivots take Excel's Date Filters › Between as `PivotDefinition.dateFilters`: each `PivotDateFilter` keeps the source rows whose field holds a date from `start` through `end`, whole days, on any source field. Clear Filter From and the filter glyph of a field button include it.
