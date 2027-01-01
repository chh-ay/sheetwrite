---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

When the engine stops after an internal mistake, an editable grid now starts a new one and goes on. Every finished change is there, saved or not, and a message shows the one that isn't, with a button to copy its text. Undo starts anew. Before, the grid could look alive while it took no more edits, and everything since the last save was lost.

- `engine-failed` also tells which change was being made (`change`). After `preventDefault()` the grid doesn't restart and shows no message.
- `engine-restarted` is new and comes after every restart. Its `notMade` gives the finished changes that the new workbook doesn't have, when one of them can't be made again.
- An editable grid loads `families/memory.wasm` about a second after its start. If your app serves the engine's files by name, serve this one too.
- `isSheetwriteReady()` stays `true` after a stop, and you can make a new grid or store at once, without another `initSheetwrite()`.
- If your app destroys the grid and creates another one in `engine-failed`, call `event.preventDefault()` there.
