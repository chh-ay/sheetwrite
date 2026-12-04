---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Give each table its own AutoFilter, as Excel does: filter buttons on its header row with the AutoFilter dropdown, filters that hide only its data rows beside the worksheet AutoFilter, Table Design › Filter Button and Data › Filter, Clear and Reapply in a table, and the filters in XLSX in the table part's `autoFilter`. A table column's filter is `WorkbookTableColumn.filter`. `ColumnFilter`, `CustomColumnFilter`, `FilterCondition` and `DynamicDateFilter` are still exported from `@sheetwrite/core`.
