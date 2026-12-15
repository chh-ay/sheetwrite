---
"@sheetwrite/wasm": patch
---

Pivots and the other functions that load as engine families run faster: building a pivot over 100,000 rows takes about 16% fewer instructions. A family checks its stack only where a call can overflow it, not on every return as well, and the pivot module keeps its own copy of the small cell-value, compare and hash functions it calls for each row.
