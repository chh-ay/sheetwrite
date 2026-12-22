---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

**Breaking:** a sheet can no longer be larger than Excel's, 1,048,576 rows by 16,384 columns. `maxRowsPerSheet` and `maxColumnsPerSheet` still lower the limit, but a higher value is refused when you set it: formulas can't name the cells past Excel's last row and column. If your data has more rows, split it over several sheets, or use a paged data source that filters on the server.
