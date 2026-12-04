---
"@sheetwrite/core": patch
---

A border without a color of its own draws in the theme's new `automaticBorder` color (`--sheetwrite-automatic-border`), Excel's Automatic: black on a light sheet, as before, and light on the dark theme, where it used to draw black and all but vanish. A border with a color keeps it.
