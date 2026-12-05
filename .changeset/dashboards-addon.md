---
"@sheetwrite/core": minor
---

Dashboards are an add-on: `dashboardsAddon()` from the new `@sheetwrite/core/dashboards` entry point, installed with `initSheetwrite({ addons: [dashboardsAddon()] })`, shows dashboard sheets and adds Insert › Dashboard (New Dashboard and KPI Card) to the ribbon and toolbar. Without it, dashboard sheets are still kept by snapshots, undo, sync, XLSX and `grid.actions.newDashboard()`, but show no items, and a page that shows no dashboards no longer carries the dashboard view's loader. The ribbon, the toolbar and the KeyTips now read one command registry, into which an add-on places its own groups, and the cell context menu, the ribbon's menus and the toolbar take each built-in command's label, glyph and handler from one table.

Migration: in an app that shows dashboards, `import { dashboardsAddon } from "@sheetwrite/core/dashboards"` and add `dashboardsAddon()` to `initSheetwrite({ addons })`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
