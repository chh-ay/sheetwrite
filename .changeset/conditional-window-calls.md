---
"@sheetwrite/wasm": patch
---

Conditional-format formula rules read faster in a window: a function call reuses the argument list of the call before it instead of allocating one, the argument helpers every call takes are inlined again in the engine that carries every function, and a rule's evaluation at each cell is inlined into the window's loop.
