---
"@sheetwrite/wasm": minor
---

A model pivot whose values are measures lists the items Excel's PivotTable over its data model lists: every item of a field's table, including the "(blank)" item of keys that match no row, and every combination of the items of different tables, minus the items where every measure is BLANK. So a region whose customers have no orders shows when a measure such as `=COUNTROWS(Customers)` has a value there, and a region where every measure is BLANK is left out. The rows were checked against Excel's own pivot tables.
