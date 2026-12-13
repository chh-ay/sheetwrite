---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

The formula bar and the cell editor write a date with a time as Excel's formula bar does, with two spaces between them (`1/15/2026  9:30:00 AM`), and open a date Excel cannot show, one before 1900 or past 9999 whose cell fills with `#`, as its stored number (`-1`). Find, Look in: Formulas, compares those same texts, as Excel's Find does: such a date matches `-1`, never `#`.
