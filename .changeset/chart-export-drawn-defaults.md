---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Excel draws an exported chart as Sheetwrite draws it. XLSX export used to leave out elements whose absence Excel reads its own way, so Excel smoothed line and scatter series, gave them automatic markers and a 3 pt line, drew a line through scatter points, drew negative bars without their fill, rounded the chart's corners and put a legend without a position on the right. The writer now writes each series's `c:smooth`, its marker (`c:symbol val="none"` on a line series without markers), its line width, no line on a scatter series without one, `c:invertIfNegative`, `c:roundedCorners`, the bar layout and the legend position Sheetwrite draws.

Column and bar charts lay their bars out as Excel's default does, at a gap width of 219% and a series overlap of -27%, and a scatter series without a marker draws Excel's automatic 5 pt circle. On import, a line or scatter series without `c:marker` gets automatic markers, as Excel draws it.
