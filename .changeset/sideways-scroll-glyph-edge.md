---
"@sheetwrite/core": patch
---

A sideways scroll paints the same pixels as a full repaint where a number ends on the row headers' edge: with subpixel text (Chromium on Linux and Windows), the faint edge of its last glyph no longer differs between the two.
