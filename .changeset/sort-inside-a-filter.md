---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Opening and saving an `.xlsx` file keeps the sort that was made with a sheet's filter buttons. Excel stores it inside the filter, and it was dropped without a warning. It follows inserted and deleted rows and columns. A sort that can't be read, or whose key column was moved away, is reported.
