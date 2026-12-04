---
"@sheetwrite/charts": patch
---

The chart drawing code stays out of a page's first chunks with every bundler. With Vite 8 (Rolldown), `chartsAddon()` used to pull it into the page's initial chunks, because the drawing code and the add-on shared the view cache module; the add-on now hands its view cache to the lazily loaded renderer instead.
