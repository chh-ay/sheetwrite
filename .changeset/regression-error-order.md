---
"@sheetwrite/wasm": patch
---

`FORECAST`, `FORECAST.LINEAR`, `SLOPE`, `INTERCEPT`, `PEARSON`, `RSQ` and `STEYX` show the same error as Excel when a formula has more than one mistake, and `#VALUE!` for an empty list. `FORECAST` with an empty first argument forecasts for 0. `COUNT` and `COUNTA` no longer show an error when an array function inside them fails.
