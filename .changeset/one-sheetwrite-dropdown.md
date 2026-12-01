---
"@sheetwrite/core": patch
---

Every dropdown in Sheetwrite's dialogs, panels and menus (Format Cells, Data Validation, Find and Replace, the AutoFilter conditions, the Chart, PivotTable Fields, Sort, Name Manager, Measures, Relationships, Queries, KPI card and version history panels, and the ribbon's table picker) is now one Sheetwrite dropdown instead of the browser's `<select>`. It looks the same in every browser and theme, shows a check on the chosen option, and opens its list over the page, so a scrolling panel no longer clips it; the list closes when its field scrolls away, as Excel's drop-down lists do. Up and Down, Home and End, Page Up and Page Down, typing an option's first letters, Enter, Escape and Alt+Down work as in Excel's dialogs, and the rows are 44 px tall on a touch screen. `.sheetwrite-select` now styles that dropdown's button, which holds a `.sheetwrite-label` and a `.sheetwrite-chevron`, instead of a box around a native `<select>`.
