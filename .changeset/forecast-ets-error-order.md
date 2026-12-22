---
"@sheetwrite/wasm": patch
---

When a `FORECAST.ETS` formula has more than one mistake, it shows the same error as Excel: `#VALUE!` for text that isn't a number, then `#N/A` for values and a timeline of different sizes, then `#NUM!` for an option out of range.
