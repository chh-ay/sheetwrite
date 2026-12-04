---
"@sheetwrite/core": patch
---

Scroll sheets with cell borders faster. A sideways scroll now shifts the last frame and paints only the columns it exposes, as it already did for sheets without borders. Next to the seam where the shift cut border lines in half, it repaints back to a cell edge. Each frame strokes each kind of border line once, over every cell's fill, as Excel draws borders.
