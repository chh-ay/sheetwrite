---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

A saved document whose formulas need a part of the engine that loads later, such as `FACT`, `ROMAN` or `DEC2BIN`, shows their results as soon as it opens. Before, those cells stayed gray until somebody edited a cell.

`families.onAsked(listener)` of `@sheetwrite/wasm` tells when an engine call needs a part that isn't loaded. Code that uses that package without `@sheetwrite/core` calls `families.loadPending()` there.
