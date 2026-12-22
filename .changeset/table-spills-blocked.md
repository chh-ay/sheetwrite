---
"@sheetwrite/wasm": patch
---

A formula in a table whose result is more than one cell shows `#SPILL!`, and so does a spill that reaches a table, as in Excel. Both used to spill, and Excel refused to open an exported workbook that had such a formula in a table. The values come back when the table no longer covers them.
