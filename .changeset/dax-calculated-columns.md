---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Data model: calculated columns, as Power Pivot's. A calculated column adds a DAX formula column to a model table, computed per row; measures read it and model pivots group by it. The store's `getCalculatedColumns`, `setCalculatedColumn` and `removeCalculatedColumn` and the Calculated Columns panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them. The field list no longer squeezes a pivot's own fields to nothing when related tables or measures fill its pane, and on a phone the first Field List press opens it. XLSX export writes them into Excel's data model with their values, Excel calculates the same values, and import reads them back from Excel's files.
