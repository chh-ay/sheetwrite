---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

`TODAY()` and `NOW()` show the user's local time, as Excel does, daylight saving time included. They used UTC before, so `TODAY()` was a day off for some hours of each day. A date typed without a year, such as `Jan 15`, takes the year from the same clock.

`store.recalculateVolatile(date)` shows the date in local time too. For a result that is the same in every time zone, pass a local time such as `new Date(2026, 6, 13, 18)` instead of a fixed instant.
