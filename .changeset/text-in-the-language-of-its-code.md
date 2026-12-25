---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

`TEXT` shows month and day names in the language that a date code names, as Excel does: `=TEXT(45000,"[$-407]mmmm")` is `März`, no longer `March`. German, French and English are known.

A code can name a language without a region, in `TEXT` and in the format of a cell: `[$-7]mmmm` shows German names. Before, a cell showed them in the language of its column.

A column whose `numberLocale` is no language no longer makes numbers of other columns show in US English.

A grid with numbers shows its first values a little sooner. It no longer prepares four languages before the first number.
