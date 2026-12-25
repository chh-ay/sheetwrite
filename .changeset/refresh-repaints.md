---
"@sheetwrite/core": patch
---

`grid.refresh()` paints a custom renderer again when what it draws has changed but no cell has, as its description says. The grid kept its last picture until something else changed.
