---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Chart axes get Excel's Format Axis › Labels › Label Position (`ChartAxis.labelPosition`: `low`, `high` or `none`; absent is Next to Axis). Low and High move an axis's labels to that end of the axis it crosses, so a bar or column chart with negative values can keep its category labels clear of the bars, and None hides the labels but keeps the axis line. XLSX reads and writes it as `c:tickLblPos`; before, a workbook that set Low, High or None drew its labels next to the axis.
