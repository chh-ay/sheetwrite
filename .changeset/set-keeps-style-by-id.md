---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Writing a value without a style is faster again: the write keeps the cell's style by reading only its style id, not the whole cell. A thousand single-cell edits on a million-row sheet take about 13% fewer instructions. The engine has a new `CellStore.cellStyleId(sheet, row, col)` read for it.
