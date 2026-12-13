---
"@sheetwrite/wasm": patch
---

Function calls in formulas are faster, most visibly in conditional-format formula rules read across a window: a call reuses the argument list of the call before it instead of allocating one, and the argument helpers every call takes are inlined again in the engine that carries every function.
