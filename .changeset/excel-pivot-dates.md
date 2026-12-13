---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

PivotTables group dates and show Difference From as Excel does:

- A date field that the PivotTable Fields list puts on Rows or Columns gets Excel's automatic date grouping. Dates in two or more years group by Years, Quarters and Months, dates in two or more months of one year (a whole year included) by Months and Days, and dates in one month stay daily. Each part is its own grouped field (`Months (Date)`) above the date field, with its items collapsed, so the PivotTable first shows `Jan`, `Feb`, `Mar`. The groups keep Auto bounds, so a refresh keeps them over the new dates. `getPivotFields` reports the same parts in `automaticDateGroups`.
- Difference From counts a missing value as 0 on either side: a region without Q2 sales, after one with 20, shows `-20`, not `#NULL!`. A base item that lacks the cell's inner item still gives a blank cell, and % Of and % Difference From keep `#NULL!` for a cell without values.
