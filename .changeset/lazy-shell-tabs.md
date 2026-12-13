---
"@sheetwrite/core": patch
---

Sheet tabs are in the grid's first frame again. `initSheetwrite` starts loading their code alongside the engine, which takes far longer, so the tabs are ready when the grid paints. If their code is still loading, a grid with several sheets or `tabs: true` holds its first frame until they arrive, so its cells never show without their tabs; a single sheet's tabs then follow at idle. The spreadsheet shell's tabs now load the same way and always show, as in Excel, which takes about 7 KB brotli off the shell's first load.
