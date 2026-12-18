---
"@sheetwrite/core": patch
---

Version history's change cards show their kind in the colour of their title (green for Added, red for Removed, the accent for Changed) instead of a coloured start edge, and the Changes heading and its Compare with field stay at the top of the panel while the cards scroll under them. A `.sheetwrite-card` with `data-tone` tints its surface instead of drawing a coloured start edge; cell notes keep their amber edge. The new `--sheetwrite-color-text-success` token is the success colour for text. Chips (`.sheetwrite-chip`), the Keyboard shortcuts keys and the progress bar of a grid without the status bar take the control and overlay corners instead of round pill ends, and a key the browser keeps is dimmed instead of struck through.
