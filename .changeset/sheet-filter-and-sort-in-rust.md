---
"@sheetwrite/wasm": patch
---

The engine's reader and writer for `.xlsx` files keep the filter of a sheet, and how its rows were sorted. Both follow inserted, deleted and moved rows and columns. A filter by one of Excel's newer date conditions is reported; before, a table's was left out without a word.
