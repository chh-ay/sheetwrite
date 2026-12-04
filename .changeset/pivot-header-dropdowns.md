---
"@sheetwrite/core": patch
"@sheetwrite/formulas": patch
"@sheetwrite/xlsx": patch
---

Pivot tables show Excel's header and its field dropdowns. The header reads as Excel's does: the value field's caption ("Sum of Revenue") in the corner, "Column Labels" above the column items, "Row Labels" above the row items (each field's name in a tabular pivot), and "Grand Total" for the totals. Those header cells have filter buttons, which a click or Alt+Down opens: the AutoFilter dropdown with Select field, Sort A to Z and Z to A, Clear Filter, Label Filters (Date Filters on a date field), Value Filters with Top 10, and the item list with Search. Each choice changes the pivot's definition in one undo step, and a filtered field's button shows the filter glyph. Pivot definitions gain `labelFilters` and `valueFilters`, which the full engine applies; value filters rank items among their siblings and leave filtered items out of the totals, as Excel does. XLSX files read and write them as native pivot filters. A value field named like a source field is refused with Excel's "PivotTable field name already exists."
