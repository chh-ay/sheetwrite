---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`TEXT` shows month and day names in the language that a date code names, as Excel does: `=TEXT(45000,"[$-407]mmmm")` is `März`, no longer `March`. German, French and English are known, also without a region (`[$-7]`).

A grid with numbers shows its first values sooner. It no longer prepares four languages before the first number.
