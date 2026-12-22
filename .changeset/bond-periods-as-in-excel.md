---
"@sheetwrite/wasm": minor
---

Bond functions and day counts follow Excel.

- `ACCRINT` with `calc_method` FALSE, a long first period, or a first interest date before the issue date returns Excel's interest.
- Bonds that mature on the 29th or 30th keep that day after a February in `COUPNCD`, `COUPPCD`, `COUPDAYBS`, `COUPDAYSNC`, `PRICE`, `YIELD`, `DURATION`, `ODDFPRICE` and `ODDLPRICE`.
- `YIELD` with one coupon left matches Excel for every `basis`.
- `YEARFRAC` is positive whatever the order of the dates, and dates in 1900 count as in Excel.
- `DAYS360` follows Excel at the end of February.
- `DAY`, `MONTH`, `YEAR`, `WEEKDAY` and `DAYS360` round the time to a whole second, so a time less than half a second before midnight is the next day.
- A date outside 1900 to 9999 is `#NUM!` in all bond functions, as are a redemption of 0 in the `ODD…` functions and a yield too large to calculate with.
