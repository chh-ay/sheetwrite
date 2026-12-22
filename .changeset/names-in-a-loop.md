---
"@sheetwrite/wasm": patch
---

A defined name that uses itself through other names no longer freezes the workbook. It did when one of them called another name or used `OFFSET` or `INDIRECT`, such as `Two` = `IF(One>1,One,4)` with `One` = `Two(2)+1`. Formulas that use such a name show an error, as in 0.8.1.
