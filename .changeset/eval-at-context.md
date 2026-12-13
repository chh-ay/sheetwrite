---
"@sheetwrite/wasm": patch
---

Internal: the engine's function-call layer takes the evaluation's sheet and call depth as one value, so 44 functions no longer take more than five arguments. No behaviour changes.
