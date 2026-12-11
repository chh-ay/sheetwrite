---
"@sheetwrite/wasm": minor
---

The analysis engine adds `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY` and `FORECAST.ETS.STAT`, Excel's exponential-smoothing forecasts with seasons, data completion and aggregation. Excel does not publish its method, so the functions follow rules found by testing Excel and verified bit for bit: with an explicit seasonality, forecasts and statistics match Excel on all 174 recorded values and on 6,000 random series. The Excel function coverage page lists what can still differ: the last digits of `FORECAST.ETS.CONFINT`, and the season length detected when the seasonality is omitted.
