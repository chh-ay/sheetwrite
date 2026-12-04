---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A conditional format can cover several areas, as Excel's Applies to lists them: `ConditionalFormatRule.ranges` holds the areas after `range`. The rule's formulas are written for its first area's top-left cell, and top, average, duplicate and unique rules, colour scales, data bars and icon sets read all its areas together. XLSX import keeps a `sqref` with several areas as one rule and export writes the same `sqref`, where import used to split it into one rule per area. Inserting and deleting rows and columns, cutting and pasting move each area, and pasting over part of a rule keeps the rest of its areas as one rule.
