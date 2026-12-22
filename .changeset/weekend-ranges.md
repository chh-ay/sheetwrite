---
"@sheetwrite/wasm": patch
---

`WORKDAY.INTL` and `NETWORKDAYS.INTL` accept a range of weekends, as Excel does: `=WORKDAY.INTL(A1,5,C1:C2)` gives one date for each weekend. It used to give `#VALUE!`.
