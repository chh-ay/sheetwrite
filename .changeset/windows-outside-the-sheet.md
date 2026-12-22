---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`getDataWindow`, `getVisibleWindow` and `getClipboardWindow` read a column outside the sheet, such as `-1`, as empty on a paged sheet too. There it stopped the engine, and every later call on the workbook failed.
