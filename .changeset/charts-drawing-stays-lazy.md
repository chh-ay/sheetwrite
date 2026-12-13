---
"@sheetwrite/charts": minor
---

**Breaking:** the chart drawing code moves to its own entry point, `@sheetwrite/charts/svg`. `renderChartSvg`, `createChartRenderer`, `ChartSize` and `ChartSvgOptions` are no longer exported from `@sheetwrite/charts`. `chartsAddon()` and `createChartViewCache` stay, and an app that installs the add-on needs no change.

With every bundler, the drawing code now stays out of a page's first chunks until a grid draws a chart. Before, a build that imported `@sheetwrite/charts` from two places, such as `chartsAddon()` at startup and the package on a lazy route, could load the drawing code at startup with Vite 8 (Rolldown). The lazily loaded renderer also no longer shares the add-on's view cache module.

Migration: import these names from `@sheetwrite/charts/svg`, for example `import { renderChartSvg } from "@sheetwrite/charts/svg";`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).
