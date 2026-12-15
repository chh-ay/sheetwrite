---
"@sheetwrite/core": minor
---

Pivot IDs take at most 128 characters, as table, chart and hyperlink IDs do; a longer one fails validation with `invalid-value` at `pivots[i].id`. Shorten longer pivot IDs before loading the document.
