---
"@sheetwrite/core": minor
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A pivot table with a report filter and no row field no longer stops the engine. That also happened when the source column of the only row field was deleted. Pivots without a row field have Excel's layout: with a column field and one value, the value's name is beside the numbers and the last column is "Grand Total"; with only a column field, the item names show without an empty row below. `getPivotResult` also returns `reportCols`, the columns of the report below its filter rows, because those rows can be wider.
