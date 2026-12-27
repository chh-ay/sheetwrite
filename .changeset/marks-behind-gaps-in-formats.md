---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Number formats read the character behind `_` and `*` as Excel does, also when it is `;`, `"` or `\`. `=TEXT(-5,"0_;;-0")` is `-5`; before, it was empty, as the first `;` ended a section.

A color, a language or a currency inside quotes is plain text. `"[Red]"0` shows `[Red]5` and no longer colors the cell.

In a date format, the character behind `_` or `*` no longer decides whether `m` is a month or minutes: `mm_s` shows the month.

A format that is only a condition shows other numbers as an error, as Excel does: `=TEXT(3,"[>5]")` is `#VALUE!`; before, it was `3`. In a cell, such a number fills the cell with `#`. With a character beside the condition, only that is shown: `=TEXT(7,"-[>5]")` is `-`. With a second section, the minus sign goes: `=TEXT(-5,"[<0];0.0")` is `5`, and before it was `-5`. A text section doesn't count as one: `=TEXT(-5,"[<0]0;@")` is `-5`, and before it was `5`.

Find finds every cell that is filled with `#`, also when the format itself has no `#`.

A very long format code no longer stops the page: 4,000 each of `/` and `[s]` took 8.6 seconds.
