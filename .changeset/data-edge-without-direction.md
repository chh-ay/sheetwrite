---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`grid.dataEdge(row, col, dRow, dCol)` returns `col` when `dRow` and `dCol` are both 0. It used to run forever and freeze the page.
