---
"@sheetwrite/core": minor
---

Data sources no longer carry a protocol number. `DataSourceCapabilities` is `{ columns: "windowed" | "full-width" }`, pages are `{ start, columns, rows, revision? }`, and requests no longer have a `protocol` field. Remove `protocol: 2` from your capabilities and pages: TypeScript flags it in the capabilities, while a page that still has it compiles and the field is ignored. The `datasource-protocol-2-required` failure is gone, and a page without `rows` and `columns` arrays fails with `datasource-page-shape-invalid` instead of `datasource-page-not-protocol-2`.

`legacyFullWidthDataSource`, `LegacyRowLoader` and `LegacyRowPage` are removed. Write the data source directly: `{ capabilities: { columns: "full-width" }, getRows }`, where `getRows(request)` resolves `{ start, columns: request.columns, rows }` and each row holds a value for every key in `request.columns`.
