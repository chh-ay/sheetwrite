---
"@sheetwrite/core": patch
---

A workbook with several sheets, or `tabs: true`, shows its sheet tabs in the grid's first frame again. Their code now starts loading with the engine when the page shows the grid's loading skeleton or uses a framework adapter, and the grid's first frame waits for it, so the cells never appear without their tabs. A single sheet's tabs still load once the page is idle. The spreadsheet shell's tabs now load the same way, which takes about 7 KB brotli off the shell's first load.
