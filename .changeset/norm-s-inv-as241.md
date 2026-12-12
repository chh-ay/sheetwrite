---
"@sheetwrite/wasm": patch
---

`NORM.S.INV`, `NORM.INV`, `LOGNORM.INV` and `CONFIDENCE.NORM` compute the normal quantile with Wichura's AS 241, which gives Excel's value bit for bit far more often (34% of measured probabilities instead of 3%, and 99% in the tails); elsewhere the results stay within a few units in the last digit. `CONFIDENCE.NORM` takes the quantile of 1 − α/2, as Excel does, so its examples now match Excel exactly.
