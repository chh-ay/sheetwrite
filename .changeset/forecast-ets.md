---
"@sheetwrite/wasm": minor
---

The analysis engine adds `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY` and `FORECAST.ETS.STAT`, Excel's exponential-smoothing forecasts with seasons, data completion and aggregation. Excel does not publish its method, so the functions follow rules found by testing Excel and verified bit for bit: forecasts, statistics and detected season lengths match Excel on all 174 recorded values and on 99.9% of 6,250 random series. The Excel function coverage page lists what can still differ, chiefly the last digits of `FORECAST.ETS.CONFINT`, which depend on Excel's own normal quantile.
