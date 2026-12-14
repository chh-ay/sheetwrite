---
"@sheetwrite/wasm": patch
---

Loading cells in blocks is faster again: a column of a million numbers loads in about a fifth less time, and mixed imports gain too. The engine writes each cell of a block inside the column loop again, instead of making a call per cell.
