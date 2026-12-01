---
"@sheetwrite/core": patch
"@sheetwrite/formulas": patch
"@sheetwrite/xlsx": patch
---

Pivot row and column labels show their source field's number format, as Excel does: a date field in Rows lists dates instead of serial numbers such as 45662, and currency or percent labels keep their format. A field's format is its first data cell's, else its column's. Compact layout shows every row field in one label column, so the full engine's new `pivotRowDepths` export tells which field each output row belongs to. The labels take their format on the grid, in a dashboard's pivot view, in a PivotChart's categories and series names, and in the cells an XLSX export writes for a pivot's output. A native pivot in an exported XLSX file records each field's format on its cache field, as Excel does. Value cells keep their value field's format.
