---
"@sheetwrite/wasm": patch
---

Internal: lookups take their key and search modes as one query, GROUPBY and PIVOTBY take each axis's order and each aggregated cell as named values, and the spill staleness search returns its result instead of writing through an argument. No behaviour changes.

Long evaluator functions are split into named steps: the math, date and lambda-helper dispatchers call one function per rule, SORT checks its budget and orders its items in their own functions, GROUPBY compares groups in separate nested and flat steps, TREND and GROWTH predict in `Fit::predict`, and the reshape size estimates have one function per family.
