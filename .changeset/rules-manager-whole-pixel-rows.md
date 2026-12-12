---
"@sheetwrite/core": patch
---

On a phone, the Conditional Formatting Rules Manager's rows are whole pixels tall where the browser has CSS `round()`, so the Applies to field that a selected rule opens starts on a whole pixel and draws crisply instead of shifting by a pixel between renders.
