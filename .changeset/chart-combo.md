---
"@sheetwrite/charts": minor
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Excel's combo charts. In a column, line or area chart each series can take its own chart type (`ChartSeries.kind`: `column`, `line` or `area`, with its own `grouping`) and read a secondary value axis (`ChartSeries.secondaryAxis`). The series of one kind on one axis form one plot; plots draw areas behind columns behind lines, and the legend lists them in that order. The secondary vertical axis has its own scale and Format Axis options (`axes.y2`, `axes.y2Title`); deleting it puts its series on the primary axis, as in Excel, and `axes.x2` with `hidden: false` draws the secondary horizontal axis over the plot. Insert › Charts › Chart lists Excel's Insert › Combo Chart presets (Clustered Column - Line, Clustered Column - Line on Secondary Axis, Stacked Area - Clustered Column) and Custom Combination, each with its own icon; the chart panel sets each series's chart type and axis, and the Format pane formats the secondary axes. XLSX reads and writes them as Excel's plots on two pairs of axes, so an Excel combo chart imports and Excel opens Sheetwrite's combo charts as the same chart. `chartPlots`, `chartLegendOrder` and `isComboChart` are new in `@sheetwrite/core/codec`.
