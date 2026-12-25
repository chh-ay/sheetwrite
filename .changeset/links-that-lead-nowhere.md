---
"@sheetwrite/core": patch
---

A link whose cells aren't in the workbook any more says so when a user follows it. Ctrl+click and a tap did nothing before, and Open Hyperlink showed a technical error. `grid.activateHyperlink()` throws as before.
