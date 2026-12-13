---
"@sheetwrite/core": patch
"@sheetwrite/charts": patch
---

A PivotChart's legend, title and plot sit clear of its field buttons, as Excel lays them out: a bottom legend no longer starts under the axis field button. Core tells a chart renderer how much of the chart's top and bottom its controls cover through the new optional `MountedChart.reserve`, and `renderChartSvg` takes the same space as its `reserve` option.
