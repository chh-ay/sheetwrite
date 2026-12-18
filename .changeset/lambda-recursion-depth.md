---
"@sheetwrite/wasm": patch
---

A recursive `LAMBDA` now goes about 226 calls deep with one parameter and 255 with two, instead of 64. Past that, or where a deep recursion would run out of stack in any engine family, the formula returns `#NUM!` instead of stopping the engine.
