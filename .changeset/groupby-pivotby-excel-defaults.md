---
"@sheetwrite/wasm": patch
---

GROUPBY, PIVOTBY and PivotTables group and lay out as Excel does.

- A blank, 0, `FALSE` and empty text are four keys, and the blank key comes last however the keys sort. PivotTables keep the same four items, as Excel's do.
- Headers show only when `field_headers` is 2 or 3. Generated headers read `Row Field 1`, `Column Field 1` and `Value 1`, and PIVOTBY puts its column field names in a row above the column items.
- Without `total_depth`, both functions add only the grand total, whatever the number of fields. With subtotals, a subtotal row leaves the levels below its key empty, and the grand total reads `Grand Total`.
- A PIVOTBY row and column with no source rows in common is empty, not 0.
