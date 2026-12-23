---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

**Workbooks with many large, mostly empty sheets open now, and take far less memory.** Until now empty cells counted toward the size limit, so 50 sheets with only a few filled cells each could be refused.

**Breaking:** one limit replaces three. `maxFilledCells` (25,000,000 by default and at most) counts the cells of the whole workbook that have content or a format of their own. `maxDenseCells`, `maxLocalPagedCells` and `maxLogicalCellsPerSheet` are gone from `SnapshotResourceLimits`.

- If you lowered `maxDenseCells` or `maxLocalPagedCells` to bound memory for untrusted files, set `maxFilledCells` instead.
- An edit that would fill too many cells is rejected with a `resource-limit` issue whose resource is `filled-cells`. It replaces `sheet-cells` and `local-paged-cells`.
- Another user's edit is never refused for this limit.
- In `@sheetwrite/wasm`, `CellStore.setStorageLimits` and `isLocalPaged` are gone. The engine chooses how it stores a sheet, and `storedCells()` counts the filled cells.
