---
"@sheetwrite/wasm": patch
---

`TEXTBEFORE`, `TEXTAFTER`, `TEXTJOIN` and `ARRAYTOTEXT` limit their result to 32,767 characters as Excel counts them, where an emoji counts as two. A longer result is an error, as in Excel; before, a text of 20,000 emoji was returned.
