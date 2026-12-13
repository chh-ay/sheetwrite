---
"@sheetwrite/core": patch
---

On macOS, Shift+F10 and the context menu key on a sheet tab scroll arrow now list every sheet, as they already did elsewhere: browsers there send no `contextmenu` event for those keys, so the arrows now handle the keys themselves. The tab strip also no longer shows a scrollbar. Its arrows replace it, as in Excel, and on macOS an overlay scrollbar used to show over the arrows after each scroll and take the next click on their lower half.
