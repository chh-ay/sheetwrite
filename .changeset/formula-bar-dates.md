---
"@sheetwrite/core": patch
---

The formula bar and the cell editor show a date, a time or a percentage as Excel's formula bar does in every column but a text one, not only in a `general` column: a date in the short date (`1/5/2025`), a date with a time as `1/5/2025 9:30:00 AM`, and a percentage as `15%`. Before, a `number` or `currency` cell in a date or percent format showed its stored number (`45662`, `0.15`), and a `date` column showed `2025-01-05`. Typing the shown text back in a `number`, `currency` or `date` column reads the same value.
