---
"@sheetwrite/core": patch
---

A page scrolls on when the pointer is over a chart, picture or slicer whose sheet cannot scroll any further. The object kept every turn of the wheel, so a page with a chart in it stopped there.

A spreadsheet adds empty columns only for the width that its own columns leave free. A sheet whose columns fill the element exactly no longer scrolls sideways into empty columns, and one with many narrow columns is filled up to the edge.
