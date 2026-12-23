---
"@sheetwrite/core": minor
---

**Breaking:** a limit that does not exist is refused with an error, not ignored. This holds for `snapshotResourceLimits`, for `resourceLimits` of `validateWorkbookSnapshot`, for `transactionResourceLimits` and for `limits` of `openCsv` and `previewCsv`; limits for XLSX files and sync already worked like that. In plain JavaScript, an app that still sets `maxDenseCells`, `maxLocalPagedCells` or `maxLogicalCellsPerSheet` would otherwise have opened files without the protection it asked for. The error names the limit to set instead: `maxFilledCells`.
