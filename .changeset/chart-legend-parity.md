---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Chart legends look and behave like Excel's. Each entry's key follows its series: a line, with the series's marker, for a line series; the marker for a scatter series; a 7 px square for columns, bars, areas and slices. Entries use Excel's 9 pt text and spacing, and a top or bottom legend that does not fit on one row wraps into centred columns of equal width. A bar chart lists its series bottom up, as its bars stack.

The legend gains Excel's Top Right position (`legend: "topRight"`), Format Legend › Show the legend without overlapping the chart (`legendOverlay`), and deleted entries (`deletedLegendEntries`), all in the new Format Legend pane and in XLSX as `c:legendPos val="tr"`, `c:overlay` and `c:legendEntry`. An XLSX export of a store caches each chart series's name, categories and values, as Excel's save does; Excel applies a deleted legend entry only with the cache.
