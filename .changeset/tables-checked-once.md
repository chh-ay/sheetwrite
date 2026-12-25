---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

The engine alone decides whether a table fits the workbook:

- `assertWorkbookTables`, `validWorkbookTable` and `WorkbookTableResourceLimits` are removed. Use `validateWorkbookSnapshot` to check a saved workbook.
- `DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS` keeps `maxTables`, `maxColumnsPerTable` and `maxNameLength`.
- `CellStore.setTable` takes `isNew` as its last argument, and refuses a new table whose ID is taken.
- Merging filled cells in a table is refused at once. Before, a dialog first asked which values may be discarded.
- The error texts `workbook-table-invalid` and `workbook-table-limit-exceeded` are gone. A store that can't open a table throws `store-table-invalid` with the code `invalid-snapshot`, also when there are too many tables.
