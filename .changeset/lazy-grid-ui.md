---
"@sheetwrite/core": patch
---

A grid's first load is smaller: the context menu, the sheet tabs, the note popover, the list dropdown, the custom-editor host and the chart layer now load on first use, with no API change. The grid preloads them once its first frame has painted and the page is idle, or as soon as a pointer or focus reaches it, so a first right-click or tab switch shows no delay. A right-click that comes before the menu's code arrives opens the menu when it does. The tab bar keeps its height while its tabs load, and a workbook with several sheets, or `tabs: true`, loads its tabs at once.
