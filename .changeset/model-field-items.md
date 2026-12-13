---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

A filter on a model pivot's field from a stored table or a calculated column now lists the field's items: the pivot's Row and Column Labels dropdowns, PivotTable Fields and Keep Only Selected Items read them from the engine (`pivotQuery` answers a model field's distinct values), as they read a worksheet table's column. The dropdown and the field list name such a field by its column name.
