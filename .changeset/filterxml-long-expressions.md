---
"@sheetwrite/wasm": patch
---

`FILTERXML` reads an XPath expression with any number of `and`, `or`, `|`, `=`, `+` or `*` in a row. About 800 in one expression used to stop the engine: the workbook could not be used any more, and text functions failed in every other open workbook. Comparing two long lists of nodes in a condition is also faster and counts towards the work limit, so it ends in `#NUM!` instead of freezing the page.
