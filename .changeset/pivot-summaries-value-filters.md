---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/formulas": minor
---

Pivot value fields add Excel's Product, StdDev, StdDevp, Var and Varp summaries (`PivotAggregation` `"PRODUCT"`, `"STDEV"`, `"STDEVP"`, `"VAR"`, `"VARP"`), captioned "StdDev of Sales" as Excel does; XLSX reads and writes them. A value-filtered pivot (Top 10 and Value Filters) updates on a source edit instead of building again: at 100,000 source rows an edit takes about 0.015 ms instead of about 50 ms.
