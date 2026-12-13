---
"@sheetwrite/core": patch
---

The ribbon's tab row controls (More tabs, Shortcuts, Compact and the collapse chevron) read as part of the row of tab labels: they take a tab's side padding, and Compact, pressed, shows a light accent tint instead of a heavy accent outline. On a touch screen they paint a box 8 px shorter than a tab, level with the tab labels, while a transparent area keeps the whole 44 px target, and a chevron alone is a whole target wide.
