---
"@sheetwrite/wasm": minor
---

The analysis engine adds `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY` and `FORECAST.ETS.STAT`, Excel's exponential-smoothing forecasts with seasons, data completion and aggregation. Excel does not publish its method, so the functions follow rules found by testing Excel: of 141 recorded Excel values, 91 match bit for bit and 49 within 5e-15. The Excel function coverage page lists the cases that can still differ, such as series where Excel forecasts from its starting trend.
