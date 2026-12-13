---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Bar charts put the first category next to the origin, at the bottom, and draw each category's first series lowest, as Excel does; their legend and data table already listed the series bottom up. Format Axis › Categories in reverse order (`ChartAxis.reverse` on the category axis) runs the categories from the far end, moving the value axis to the top of a bar chart or the right of a column, line or area chart, with the bars, legend and data table following. XLSX writes and reads it as the category axis's `c:orientation val="maxMin"`, with the value axis's `c:axPos` at the far end, as Excel saves it.
