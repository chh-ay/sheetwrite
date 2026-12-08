---
"@sheetwrite/xlsx": patch
---

Excel opens an exported PivotTable that groups dates or number ranges without a repair. The pivot cache now lists the items of every field a grouping groups, and writes a date grouping's field as dates, as Excel's own save does. Before, Excel stopped with "The PivotTable report was saved without the underlying data" and removed those PivotTables, because the cache holds no records and the grouped field listed none of its values.
