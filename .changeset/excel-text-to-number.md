---
"@sheetwrite/wasm": patch
---

Text reads as a number, and character codes work, as in Excel:

- `VALUE`, arithmetic and number arguments read a currency sign (`-$5`, `5 €`), parentheses for a negative (`(1,000)`), a fraction (`1 1/2`), a month name (`Jan 15, 2024`, `15-Jan-24`, `Sept-2024`), a date with a two-digit year or a time (`1/31/24 13:30`, `2024/1/31 1:30 PM`), and Arabic-Indic and other native digits (`١٢٣`).
- Text Excel does not read stays text: `1E308`, a number before a no-break space or a tab, `31/1/2024` and `2024-01-31T06:00`.
- `CHAR` and `CODE` use the Windows-1252 code page, so `CHAR(128)` is "€", `CODE("€")` is 128, and `CODE` of a character outside the page is 63.
- `UNICHAR` of a surrogate or a noncharacter, such as 55296 or 65535, is `#N/A`.
- `TEXTJOIN` takes a missing delimiter as empty text and a missing ignore_empty as TRUE, so `TEXTJOIN(",",,"a","","b")` is "a,b".
