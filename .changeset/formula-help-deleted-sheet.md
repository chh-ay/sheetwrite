---
"@sheetwrite/core": patch
---

Formula help's result preview no longer reads a sheet that is gone. When the host deleted the edited cell's sheet, or disposed the store, while typing paused, the pending preview threw `Sheetwrite: unknown sheet` from a timer. It now shows no preview for that cell.
