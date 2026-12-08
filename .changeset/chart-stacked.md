---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Column, bar, line and area charts get Excel's Stacked and 100% Stacked types (`ChartDefinition.grouping`: `stacked` or `percentStacked`). Each series stacks on the ones before it: bars stack positive and negative values apart, lines and areas keep a running total, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Stacked bars overlap fully at Excel's 150% gap width, their data labels sit in the middle of each bar, an area's labels sit in the middle of its band, and a stacked column, line or area chart's legend at the side lists the last series first, as Excel does. Insert › Charts › Chart and the chart panel's types list the eight new types, each with its own icon. XLSX reads and writes them as `c:grouping`, with Excel's gap width and overlap.
