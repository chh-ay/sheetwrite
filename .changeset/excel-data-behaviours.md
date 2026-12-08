---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Sorting, AutoFill, Paste Special and Center Across Selection follow Excel:

- A sort puts space and punctuation before text digits, then letters, as Excel's Data › Sort does (Microsoft's sort order table lists the digits first).
- AutoFill counts up a whole number and a space at the start of text: `1 Apple` fills `2 Apple`, `3 Apple`…, before any number at the end, and without the zero padding of `01 Apple`.
- Paste Special with Divide gives the error value `#DIV/0!` when a number is divided by a copied 0, not the formula `=1/0`.
- Center Across Selection stops at a cell that holds empty text: a title centres in its own cell when the next cell holds `""`.
