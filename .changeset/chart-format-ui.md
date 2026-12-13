---
"@sheetwrite/core": minor
"@sheetwrite/charts": patch
---

Charts can be formatted by hand in the grid, as in Excel (#1381). A selected chart shows the **Chart Elements** button (+), with check boxes for Axis Titles, Chart Title, Data Labels, Gridlines and Legend. The contextual **Chart Design** tab shows while a chart is selected, with **Add Chart Element**, **Quick Layout** (Layout 1 to 11), **Change Colors** and **Chart Styles**. **Format Chart Area…** on the chart's menu, and **More Options…**, open the **Format** pane, whose Element list picks the chart area, the plot area, an axis, the data labels or a series and shows its Fill, Border or Line, Marker, Axis Options, Label Options and Number sections. Each change is one undo step. `grid.getSelectedChart()` returns the selected chart. The pane and the flyout load with the side panels, on first use.
