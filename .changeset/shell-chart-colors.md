---
"@sheetwrite/core": patch
---

The ribbon's Change Colors, Chart Styles and Slicer Styles galleries show their colours when the ribbon is part of the spreadsheet shell. The chart colour variables `--sheetwrite-chart-1` to `--sheetwrite-chart-8` are now set on `.sheetwrite-shell` as well as on the grid, in the light and dark themes, so a gallery that opens in the shell, outside the grid, draws each palette instead of empty tiles.
