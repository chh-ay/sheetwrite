---
"@sheetwrite/core": patch
---

The find and replace bar, the dashboard, chart frames, cell notes, input messages and the status notice now use the shared control primitives and CSS tokens, so they follow `--sheetwrite-py`, `--sheetwrite-px`, the font size and the radius policy along with every other control. A selected chart now marks itself with `data-selected` instead of the `sheetwrite-object-selected` class, and a slicer value no row has is marked `data-empty` instead of `data-no-data`.
