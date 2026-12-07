---
"@sheetwrite/wasm": patch
---

Internal: lookups take their key and search modes as one query, GROUPBY and PIVOTBY take each axis's order and each aggregated cell as named values, and the spill staleness search returns its result instead of writing through an argument. No behaviour changes.
