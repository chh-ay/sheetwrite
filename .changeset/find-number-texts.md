---
"@sheetwrite/wasm": patch
---

Find is faster on large sheets. A search skips runs of numbers that the query can't match, and `CellStore.findTextsStart`, `findTextsBuild` and `findTextsEnd` let the host write the text of every number of a sheet ahead of time, a chunk at a time, so a search compares those texts instead of writing them per keystroke. Any change to cell values drops the texts until the next build.
