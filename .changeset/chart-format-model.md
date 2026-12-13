---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Charts hold Excel's chart element formatting (#1381). `ChartDefinition` gains `dataLabels` (Value, Category Name, Series Name, Percentage, Label Position and number format), `colors` (Chart Design › Change Colors: Colorful Palettes 2 to 4 and Monochromatic Palettes 1 to 13), `chartArea` and `plotArea` (Fill and Border), and `axes.x` and `axes.y` (Bounds Minimum and Maximum, Major unit, number format, and major and minor gridlines). Each `ChartSeries` gains `fill`, `line` (color, width in points and dash type), `marker` (Built-in type and size) and its own `dataLabels`. Colors are `#rrggbb` or a theme accent, `accent1` to `accent6`. Every field is optional, and an absent field keeps the automatic format, so existing documents draw as before.

XLSX export writes them as DrawingML: `c:spPr`, `c:marker`, `c:dLbls`, axis `c:scaling`, `c:majorUnit`, `c:numFmt` and gridlines, and a Chart Colors part for the palette. The import reads them back, and keeps Excel's automatic colors automatic. The chart's style IDs round-trip as they are: `style`, the ID of its Office Chart Style part (Chart Design › Chart Styles), and `legacyStyle`, its `c:style`.

An exported chart now has major gridlines on its value axis, as Sheetwrite draws it and as Excel's new charts do; before, Excel opened it without gridlines.
