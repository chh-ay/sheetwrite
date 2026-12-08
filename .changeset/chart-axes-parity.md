---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Chart axes draw as Excel's do. An automatic value axis leaves 5% of the data's span past each end before rounding to its major unit (a maximum of 8 gets an axis to 9, as in Excel), ticks sit as close as Excel's, the category axis line is light grey, and category labels sit next to the zero line when values go negative. Area charts fill opaquely and put their points on the tick marks, edge to edge; Axis position › On tick marks (`ChartAxis.onTickMarks`) sets it on line and area charts. Dates on the category axis make a date axis that places each point by its date, a slot per day, month or year, as Excel's Automatic axis does; Axis Type (`ChartAxis.type`) picks Text axis or Date axis.

Chart Elements › Axes and Quick Layouts 2, 8 and 11 delete axes (`ChartAxis.hidden`), Format Data Series › Series Options sets Gap Width and Series Overlap (`gapWidth`, `overlap`), and line charts get Excel's Quick Layout 12. XLSX writes and reads them as `c:delete`, the value axis's `c:crossBetween`, `c:gapWidth` and `c:overlap` (a bar chart without them draws at Excel's 150 and 0) and `c:dateAx` with `c:auto`.
