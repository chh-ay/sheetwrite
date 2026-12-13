---
"@sheetwrite/core": patch
---

With a formula's error value, such as `#DIV/0!`, among the selected cells, the status bar shows only Count, as Excel does: Excel can't total cells that hold an error, so it shows no Sum or Average. Before, the error counted as text and Sum and Average showed the other cells' totals. `SelectionSummary` has a new `errorCount` field, so a status bar of your own can do the same.
