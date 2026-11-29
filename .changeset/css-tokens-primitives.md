---
"@sheetwrite/core": patch
---

The stylesheet now takes its sizes and colours from a few inputs in the new `styles/tokens.css`: `--sheetwrite-py` and `--sheetwrite-px` (density), `--sheetwrite-font-size` and `--sheetwrite-type-ratio`, `--sheetwrite-radius-policy`, the pointer targets, and the surface, ink, accent, line, danger, warning and success colours. Spacing, control heights, radii, focus rings, hover and selected colours, shadows, layers and motion are derived from them, so setting one input on the grid or a widget changes every control it reaches. The new `styles/primitives.css` defines the shared controls, surfaces and rows the widgets are moving onto. `grid.css` imports both, so imports stay the same. The chart series colours moved from `charts.css` to `tokens.css`. The notes, the input message, the action status, the fill tip and the data validation list now use the scale: their padding, radius and shadow move by up to a few pixels.
