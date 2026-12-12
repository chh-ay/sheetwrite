---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Column, bar, line and area charts get Excel's Stacked and 100% Stacked types (`ChartDefinition.grouping`: `stacked` or `percentStacked`). Each series stacks on the ones before it: bars stack positive and negative values apart, lines and areas keep a running total, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Stacked bars overlap fully at Excel's 150% gap width, their data labels sit in the middle of each bar, an area's labels sit in the middle of its band, and a stacked column, line or area chart's legend at the side lists the last series first, as Excel does. Insert › Charts › Chart and the chart panel's types list the eight new types, each with its own icon. XLSX reads and writes them as `c:grouping`, with Excel's gap width and overlap.

Automatic value axes step as Excel's do: by 1, 2 or 5 times a power of ten (never 2.5), in at most 12 steps, with ticks at least 44 px apart across a bar chart's or a scatter chart's horizontal axis. A 100% stacked bar chart at Insert › Chart's size now steps by 20%, and a bar chart with a side legend by 2, as in Excel.
