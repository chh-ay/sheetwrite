---
"@sheetwrite/wasm": patch
---

A lookup over a range of values checks the 64 MiB range limit against the text in its own cells. Before, on a sheet that isn't paged, it counted the cells at the start of the sheet's first column instead, so long text beside a lookup's column could make the lookup return `#NUM!`, and a lookup over a column of long text past the limit could return a result where any other range read returns `#NUM!`.
