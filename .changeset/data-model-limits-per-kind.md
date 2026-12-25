---
"@sheetwrite/wasm": patch
---

A workbook opens when its data model holds more than 1,024 relationships, measures, calculated columns and date tables in all. Each kind may have 1,024, as before; the engine wrongly counted all of them together.
