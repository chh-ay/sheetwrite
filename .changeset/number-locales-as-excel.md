---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

A column's `numberLocale` shows numbers and dates as Excel shows them in that locale. For en-US, en-GB, de-DE and fr-FR the separators, month and day names, short date and long time are Excel's own, read off in Excel with Windows set to each region, which differ from the browser's `Intl` (fr-FR groups digits with a space and abbreviates January as `janv`; de-DE abbreviates March as `Mrz`); other tags keep `Intl`'s. `/` in a date code writes the locale's date separator (`d/m/yyyy` is `15.1.2026` in de-DE), a fraction of a second its decimal separator, and `mmmmm` the month's first letter. A `[$-407]` tag in a date code shows that locale's names. `A/P` writes `A` or `P` as Excel does, where it wrote `AM` or `PM`. The formula bar shows a time in the locale's long time (`09:30:00` in de-DE, where it showed `9:30:00`) and a percentage with its decimal separator (`12,3%`).
