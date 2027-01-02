---
"@sheetwrite/wasm": patch
---

The engine's writer for `.xlsx` files writes the filter, the sort and the style of a table. Before, it refused a table that had one of them.
