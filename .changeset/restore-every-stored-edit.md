---
"@sheetwrite/core": patch
---

After a reload, edits that weren't saved yet come back reliably on sheets with a data source:

- One stored edit that can't be shown, such as cut cells whose rows aren't loaded, no longer stops all the others from being restored and sent.
- Restored formats, cleared cells, cuts and sorts are on the screen again as soon as their rows are loaded. They disappeared before, although the server had them.
- While some of them aren't on the screen yet, the grid says that changes from the last visit are still waiting to be saved, and refuses edits that move cells on those sheets, or that change merged cells, links and other objects when an earlier change of those is missing. Typing still works. The `restored` event of `SyncCoordinator` lists them in `notShown`.
