---
"@sheetwrite/formula-assist": patch
---

The predictor no longer offers to close a call while its arguments are still missing just because an earlier argument is an array constant. A `,` or `;` inside `{…}` separates the array's items, not the call's arguments.
