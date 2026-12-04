---
"@sheetwrite/queries": patch
"@sheetwrite/core": patch
---

A saved query loads a date column in the short date of the target column's `numberLocale`, `m/d/yyyy` in US English and by default, as Excel loads a date in the locale's short date, instead of `yyyy-mm-dd`. `shortDateFormat(locale)` in `@sheetwrite/core` returns that format.
