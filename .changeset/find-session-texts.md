---
"@sheetwrite/core": patch
---

Find as you type stays fast on large sheets. When the find bar opens, the grid writes the texts that searches compare, a chunk at a time between frames: the engine's text of every number, and the text of each number in a number format. The grid writes them again after an edit or a format change, or after a switch to another sheet, and frees them when the bar closes. A search that only adds characters to the last query rereads only the last matches. A number column's format rules out queries that hold a character the format can't show. A search result's `matches` are built only when first read, so the find bar's count of a million matches costs nothing extra.
