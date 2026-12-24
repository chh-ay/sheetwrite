---
"@sheetwrite/wasm": patch
---

Conditional formats know the date in every workbook. A rule such as `=A1<TODAY()` for overdue dates, and the rules "Yesterday", "Today" and "Last 7 days", marked nothing unless some cell also had a formula with `TODAY()`, `NOW()` or another function that recalculates on its own. The date also moves on with each edit, your own or another person's, so a workbook that stays open past midnight shows the new day after the next change.
