---
"@sheetwrite/core": minor
---

Dashboards are an add-on: `initSheetwrite({ addons: [dashboardsAddon()] })` shows dashboard sheets and adds Insert › Dashboard (New Dashboard and KPI Card) to the ribbon and toolbar. Without it, dashboard sheets are still kept by snapshots, undo, sync, XLSX and `grid.actions.newDashboard()`, but show no items, and a page that shows no dashboards no longer carries the dashboard view's loader. The ribbon, the toolbar and the KeyTips now read one command registry, into which an add-on places its own groups.

Migration: add `dashboardsAddon()` to `initSheetwrite({ addons })` in an app that shows dashboards. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
