---
"@sheetwrite/wasm": patch
---

`VDB`, `DDB`, `DB` and `AMORDEGRC` give the same digits as Excel for every recorded life up to a million periods. Long lives no longer take seconds: `=AMORLINC(1000,1,2,0,1E9,1E-9)` took over ten, and `VDB` gave `#NUM!` past a million periods. `AMORDEGRC` also calculates lives of 2 to 3 and of 4 to 5 years, which were `#NUM!`, and `AMORLINC` and `AMORDEGRC` with a rate of 0 are `#NUM!`, all as in Excel.
