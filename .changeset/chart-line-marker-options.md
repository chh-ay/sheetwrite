---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Line and scatter series draw with Excel's defaults and offer Excel's line and marker options. A line without a width is 2.25 pt, with round caps and joins, and markers get Excel's 0.75 pt border in the series color. Format Data Series › Line adds Compound type (Simple, Double, Thick Thin, Thin Thick, Triple), Cap type, Join type and Smoothed line (`ChartLine.compound`, `cap`, `join`, `ChartSeries.smooth`); smoothed lines run in the curves Excel draws. Marker Options offers Automatic, None or Built-in with its Type and Size, and the marker gets its own Fill and Border (`ChartMarker.fill`, `line`). The Dash marker draws as Excel's short bar. XLSX writes and reads them as `a:ln`'s `cap`, `cmpd` and join element, `c:smooth` and the marker's `c:spPr`, and a line or scatter series without `c:smooth` imports smoothed, as Excel draws it.
