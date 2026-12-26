---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

A saved document whose formulas need a part of the engine that loads later, such as `FACT`, `ROMAN` or `DEC2BIN`, shows their results as soon as it opens. Before, those cells stayed gray until somebody edited a cell.
