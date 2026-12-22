---
"@sheetwrite/wasm": patch
---

`NETWORKDAYS`, `NETWORKDAYS.INTL`, `WORKDAY` and `WORKDAY.INTL` give `#VALUE!` when a holiday is `TRUE`, `FALSE` or an empty text, as Excel does. They left such an entry out and showed a number.

`WORKDAY` and `WORKDAY.INTL` round a fraction of a day down, so `=WORKDAY(45000,-0.5)` is one workday back, and a move of zero days returns the start date even when a holiday is `TRUE` or text.
