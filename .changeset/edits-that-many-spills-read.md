---
"@sheetwrite/wasm": patch
---

An edit that thousands of spilled arrays read no longer takes time that grows with the square of their number: with 3,200 of them, about 19 ms instead of 755.
