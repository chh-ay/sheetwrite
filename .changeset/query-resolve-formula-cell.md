---
"@sheetwrite/wasm": patch
---

Internal: the engine's query reads (sorting, filtering, lookups and the text, number and logical reads of a cell) decode a formula cell through one resolver. No behaviour changes.
