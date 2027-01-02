---
"@sheetwrite/wasm": patch
---

Simple formulas calculate faster. `=SUM(IF(A1>3,B1,1),A3)`, `=MAX(B1,A1)` and `=B1*2` had become slower than in 0.8.1 because single cells took the way made for long columns. In `CellStore.edit`, clearing whole columns with many filled cells takes less than half the time, and so does undoing it.
