---
"@sheetwrite/core": minor
---

`legacyFullWidthDataSource`, `LegacyRowLoader` and `LegacyRowPage` are removed. They adapted a loader of whole-row pages from 0.3.0 to the current data source protocol. Write the data source directly instead: return `{ capabilities: { protocol: 2, columns: "full-width" }, getRows }`, where `getRows(request)` resolves `{ protocol: 2, start, columns: request.columns, rows }` and each row holds a value for every key in `request.columns`.
