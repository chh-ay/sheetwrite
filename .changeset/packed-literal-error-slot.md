---
"@sheetwrite/wasm": patch
---

Sparse and packed block writes, such as snapshot hydration and datasource pages, are as fast as in 0.7.4 again. Since typed error values became a cell kind, the search for an error's slot sat in the per-cell write of every column, which made that write a function call per cell; it now runs only for error entries.
