---
"@sheetwrite/wasm": patch
---

`NETWORKDAYS`, `NETWORKDAYS.INTL`, `WORKDAY` and `WORKDAY.INTL` give `#VALUE!` when a holiday is `TRUE`, `FALSE` or an empty text, as Excel does. They left such an entry out and showed a number.
