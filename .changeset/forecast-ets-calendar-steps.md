---
"@sheetwrite/wasm": patch
---

`FORECAST.ETS` and its related functions decide as Excel does whether a timeline steps by calendar months, quarters and years or by days. More than four dates an even 30, 31, 90 or 183 days apart go by days, and a target far in the future gives a forecast instead of `#NUM!`. Calendar dates with a date some days off, a time of day or a missing month still go by the calendar. Dates too uneven to have a usual gap give `#NUM!`. `FORECAST.ETS.STAT` shows the same step as Excel for quarterly and half-yearly dates.
