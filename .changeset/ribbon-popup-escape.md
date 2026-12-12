---
"@sheetwrite/core": patch
---

Escape closes an open ribbon popup (More groups, a folded group, a gallery) wherever the focus is. Before, a popup opened by a tap stayed open on Escape: the tap leaves the focus in the grid, and only a popup that held the focus heard the key.
