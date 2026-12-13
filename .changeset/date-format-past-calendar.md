---
"@sheetwrite/core": patch
---

A number in a date or time format that lies past the calendar (beyond about 100 million days either way) shows as a General number. Before, `formatNumber` threw for it and a grid holding one failed to open.
