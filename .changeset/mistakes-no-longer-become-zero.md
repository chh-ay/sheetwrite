---
"@sheetwrite/wasm": patch
---

Formulas that gave a wrong result without an error:

- `LET` with another `LET` inside the function of its first value: `=LET(a,SUM(LET(b,1,b)),a+a)` is 2. It was `#NAME?`.
- `FORECAST.ETS`, `FORECAST.ETS.SEASONALITY` and `FORECAST.ETS.STAT` over a timeline of more than four billion steps give `#NUM!`. They gave 0 or a number.
- Two texts that differ only in the last of more than 256 accents on one letter are no longer equal.
- `$LAMBDA_CALL`, a name of our own, could be typed as a function. It is `#NAME?` now.
