---
"@sheetwrite/core": patch
---

Each sheet keeps its own zoom, as in Excel, from 10 % to 400 % (`grid.setZoom` accepts 0.1 to 4; it was 0.5 to 2). A sheet opens at its saved `Sheet.zoom`, such as an XLSX file's `zoomScale`, and `grid.exportSnapshot()` and an XLSX export of the grid save the zoom each sheet was set to. Zoom is view state: it makes no undo step and no collaborator sees it.
