---
"@sheetwrite/wasm": patch
---

`DATEVALUE` and `TIMEVALUE` read the dates and times that `VALUE` reads, as Excel does: month names (`Jan 5, 2024`, `5-Jan-2024`), two-digit years, AM/PM, a date with a time in either order, and digits of other scripts. `DATEVALUE` of a date with a time gives its day, and `TIMEVALUE` of a date gives 0. Text Excel rejects is now `#VALUE!`: `31/1/2024` and `2024-06-01T14:00`.
