---
"@sheetwrite/wasm": patch
---

Internal: the engine passes a sheet as a typed handle instead of a bare integer. The exports, their TypeScript types and the transferred bytes are unchanged. No behaviour change.
