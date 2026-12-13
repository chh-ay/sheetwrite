---
"@sheetwrite/core": minor
---

The pivot UI is an add-on: `pivotsAddon()` from the new `@sheetwrite/core/pivots` entry point, installed with `initSheetwrite({ addons: [pivotsAddon()] })`, gives grids the PivotTable Fields panel, the PivotTable menu, the field and +/- buttons, Show Details, typed item names, GETPIVOTDATA pointing, the pivot dialogs, the PivotTable Analyze and Design tabs, Insert › PivotTable, Recommended PivotTables, PivotChart, Insert › Slicer and Timeline, the Slicer and Timeline tabs, a PivotChart's field buttons and the data model's panels. Pivots compute, display, undo, sync and round-trip through XLSX without it, slicers and timelines still show and filter, and a page that edits no pivots no longer carries the pivot UI in its first load.

Migration: in an app that edits pivots, `import { pivotsAddon } from "@sheetwrite/core/pivots"` and add `pivotsAddon()` to `initSheetwrite({ addons })`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
