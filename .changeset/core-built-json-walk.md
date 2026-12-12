---
"@sheetwrite/core": patch
---

Validating the workbook an XLSX import built measures its JSON size faster: the walk keeps no path until it finds an issue, and it scans each field name once instead of once per cell. On a workbook of a million cells the measurement takes a third less time (158 to 107 ms in Bun, 233 to 142 ms in Node). The checks, the limit and the errors are the same.

A value that is one number, one boolean, `[]` or `{}` and longer than the byte limit is now refused like every other value over the limit; the size check let it pass.
