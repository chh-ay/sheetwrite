---
"@sheetwrite/core": patch
---

The ribbon's Change Colors, Chart Styles and Slicer Styles galleries show their colours when the ribbon is part of the spreadsheet shell. The default chart colours, `--sheetwrite-chart-default-1` to `--sheetwrite-chart-default-6`, are set on `.sheetwrite-shell` as well as on the grid, in the light and dark themes, so a gallery that opens in the shell, outside the grid, draws each palette instead of empty tiles. A host's own `--sheetwrite-chart-1` to `-6` still win over them.
