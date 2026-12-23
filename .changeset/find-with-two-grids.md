---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Find is right when a page has two grids. It could miss a number in a number format, or match the number behind a date: `1` in a cell that shows "January". The same happened after another grid on the same store closed its find bar, and after `releaseEngineMemory()`.
