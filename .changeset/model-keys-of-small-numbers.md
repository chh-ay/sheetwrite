---
"@sheetwrite/wasm": patch
---

Measures over a large data model table no longer slow down when several of its columns hold only small whole numbers. `SUMX(FILTER(…),CALCULATE(…))` over 100,000 rows of eight such columns could take many seconds, and is now as fast as with any other numbers.
