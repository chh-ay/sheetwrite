---
"@sheetwrite/wasm": patch
---

Lookups read their list entries faster again on Safari and other JavaScriptCore browsers. Since cells can hold typed errors, the entry reads of VLOOKUP, XLOOKUP, MATCH and INDEX/MATCH ran 1–4% slower there; the typed error now goes through the same path as an empty cell. Results are unchanged.
