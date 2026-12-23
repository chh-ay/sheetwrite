---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

**A workbook without a grid no longer waits forever for a formula's value.** When code in a browser or worker opened a `SheetwriteStore` and kept only a promise or an event of it, the store could be removed from memory while the formula's code was still loading, so its `change` event never came. The store now stays until the code has arrived. Grids were never affected.
