---
"@sheetwrite/core": patch
---

The context menu, the AutoFilter dropdown, the ribbon and toolbar menus, colour palettes and forms, the data validation and Pick From Drop-down lists, formula help and the fill tip are now built from the shared menu, row, control, popover and tooltip primitives. Their row height, padding, radius, hover and focus ring follow the token inputs (`--sheetwrite-py`, `--sheetwrite-px`, `--sheetwrite-radius-policy`, the colours) instead of fixed pixels, and the nested shapes are concentric: a row's radius is its menu's less the menu's inset. Menus use dense rows (24 px minimum, 44 px on touch), so a row is about one pixel taller than before. The documented context menu hooks (`.sheetwrite-context-menu-item`, `-item-disabled`, `-shortcut`, `-sep`) stay; formula help no longer reads `--sheetwrite-assist-*`: set `--sheetwrite-surface`, `--sheetwrite-ink` and `--sheetwrite-line` on it instead.
