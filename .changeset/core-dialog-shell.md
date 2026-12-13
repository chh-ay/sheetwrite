---
"@sheetwrite/core": patch
---

The dialog shell (the modal frame, its header and the fields every dialog shares) loads in one chunk of its own in every bundler. Each dialog now gets it from the grid instead of importing it. Webpack no longer copies the shell into each dialog's chunk, so the shell's own code could shrink. The remaining conditional formatting, slicer, timeline, PivotChart, pivot panel and pivot dialog elements are built with the same small helper as the rest of the UI. Nothing changes in what they show or how they behave.
