---
"@sheetwrite/core": minor
---

A `set` operation without a `style` keeps the cell's style, as entering a value or formula does in Excel, so a formula written through `grid.applyTransaction` over a `mmm yyyy` cell shows a date instead of a serial. Pass `style: {}` to remove the style with the write; a `set` with a style still replaces it. See "Upgrade to 0.8.0".
