---
"@sheetwrite/core": patch
---

At a zoom other than 100%, scrolling no longer leaves text at the bottom or right edge of the grid, or just under the column headers, a shade off from what a full repaint draws. Cell borders now sit on whole screen pixels, so a border looks the same after a scroll as after a repaint.
