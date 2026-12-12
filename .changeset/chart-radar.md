---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Excel's radar charts. `ChartKind` gains `radar`: a spoke per category from the top, clockwise, a polygon gridline at each value tick, the value labels up the first spoke and each series as a closed line, as Excel draws Radar. A series with a marker draws it, as Radar with Markers does, and `ChartDefinition.radarFilled` fills each series instead, as Filled Radar does. The value axis ends at the first tick past the data, Categories in reverse order run anticlockwise, and a deleted axis keeps the web. Insert › Charts › Chart lists Radar, Radar with Markers and Filled Radar, each with its own icon, and puts a new radar's legend at the top; Chart Elements and the Format pane leave out the axis titles, data table and smoothed line a radar does not have. XLSX reads and writes `c:radarChart` with `c:radarStyle`; Excel opens the files without a repair and draws them as Sheetwrite does.
