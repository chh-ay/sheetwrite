---
"@sheetwrite/core": patch
---

When the grid refuses an edit of cells, notes, rows, columns or tables, it says why, once. Fill Down over hundreds of thousands of rows, typing into a protected cell, a note on one, or an undo that can't be done changed nothing and showed nothing. Now a notice tells the reason, such as "A5:A10 is protected, so nothing was changed." or "This change is too large to make in one step, so nothing was changed. Try it on fewer cells." In a grid with `mutationPolicy: "partial"`, it names the protected cells that an edit left out. Edits from your own code still tell only your code, in their result.
