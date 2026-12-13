---
"@sheetwrite/core": minor
---

Worksheets hold Excel's slicers and timelines as `Sheet.slicers`: floating objects anchored like charts that filter the PivotTables they connect to (Report Connections), which must share a data source. A slicer's selection is the keep-list of its field on those PivotTables and a timeline's is the date range of its field (`PivotDefinition.dateFilters`), so a slicer shows a filter set from a PivotTable's dropdown and the other way round. `grid.setSlicer`, `grid.removeSlicer` and `grid.getSlicers` change and read them, and `grid.setSlicerSelection` selects items, or the first and last day of a timeline, on every connected PivotTable in one undo step. The `setSlicer` and `removeSlicer` operations synchronize and rebase like chart operations, row and column edits move slicers with their cells, a sheet copy copies them with new names, and version history restores them.
