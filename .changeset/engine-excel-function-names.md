---
"@sheetwrite/wasm": minor
---

The formula engine no longer knows `AVG` and `POW`, names of its own that Excel does not have. `=AVG(...)` and `=POW(...)` now give `#NAME?`, as they do in Excel, and `functionNames()` no longer lists them. Write `AVERAGE` and `POWER` instead. XLSX export already wrote those names, so workbooks Sheetwrite exported are unchanged.
