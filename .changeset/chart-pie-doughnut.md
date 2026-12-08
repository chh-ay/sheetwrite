---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Pie and doughnut charts draw as Excel's do. A pie shows no automatic percentage labels; only data labels put text on its slices. Pies and doughnuts leave Excel's margin inside the plot area, so they draw at Excel's size. A doughnut draws a ring per series, the first innermost, around Excel's 75% hole. Format Data Series › Series Options › Doughnut Hole Size (`ChartDefinition.holeSize`, 1 to 90%) sets the hole, and XLSX reads and writes it as `c:holeSize`.
