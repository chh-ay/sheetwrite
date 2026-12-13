---
"@sheetwrite/core": patch
---

A grid inside a `[data-theme="dark"]` or `.dark` ancestor now paints its cells, headers and grid lines in the stylesheet's dark colors from the start. Before, the grid read its CSS theme before its host had the `sheetwrite` class, so the dark variant's custom properties, which the stylesheet sets on `.sheetwrite`, did not reach the canvas; only a host that already had the class, or a later `replaceTheme(undefined)`, got them.
