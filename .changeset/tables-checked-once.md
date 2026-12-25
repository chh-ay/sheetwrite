---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

The engine alone decides whether a table fits the workbook:

- `assertWorkbookTables`, `validWorkbookTable` and `WorkbookTableResourceLimits` are removed. Use `validateWorkbookSnapshot` to check a saved workbook.
- `DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS` keeps `maxTables`, `maxColumnsPerTable` and `maxNameLength`.
- `CellStore.setTable` takes `isNew` as its last argument, and refuses a new table whose ID is taken.
