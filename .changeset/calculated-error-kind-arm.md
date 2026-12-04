---
"@sheetwrite/wasm": patch
"@sheetwrite/formulas": patch
---

A formula whose cached result is an error reads that error from its calculated slot, which holds the error kind since typed error values (#1460). Before, that read assumed the error always came with separate error metadata and would abort the engine when it didn't. No result changes.
