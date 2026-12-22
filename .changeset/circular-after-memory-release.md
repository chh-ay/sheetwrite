---
"@sheetwrite/wasm": patch
---

Circular references survive `releaseEngineMemory()`. After it, a new formula that reads a circular one showed a number instead of 0, and `circularReferences` was empty.
