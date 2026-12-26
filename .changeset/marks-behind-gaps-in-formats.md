---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Number formats read the character behind `_` and `*` as Excel does, also when it is `;`, `"` or `\`. `=TEXT(-5,"0_;;-0")` is `-5`; before, it was empty, as the first `;` ended a section.

A color, a language or a currency inside quotes is plain text. `"[Red]"0` shows `[Red]5` and no longer colors the cell.

In a date format, the character behind `_` or `*` no longer decides whether `m` is a month or minutes: `mm_s` shows the month.
