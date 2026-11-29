---
"@sheetwrite/core": patch
"@sheetwrite/react": patch
"@sheetwrite/vue": patch
"@sheetwrite/svelte": patch
"@sheetwrite/charts": patch
---

Cover slow devices from the first byte to the first frame. The adapters' `fallback` now stays over the host until the grid's first frame is painted, including a worker renderer's first frame, and then fades out (at once under `prefers-reduced-motion`), so a slow device never shows an empty box between the engine loading and the grid painting. Without a `fallback`, the adapters show a built-in skeleton: static DOM and CSS with the column header bar, the row header strip, faint grid lines at the grid's own sizes, and the toolbar and sheet tab bands when they are on; `skeleton={false}` turns it off. A vanilla page calls `renderGridSkeleton(host, options)` before `initSheetwrite`, and `createGrid` removes the skeleton after its first frame. An opt-in shimmer is CSS only (`--sheetwrite-skeleton-shimmer: sheetwrite-shimmer`). A chart shows a static chart shape until the charts chunk draws it, a lazily loaded panel shows a skeleton body until its code arrives, and opening a large workbook shows a quiet "Opening workbook…" status while the host is `aria-busy`.
