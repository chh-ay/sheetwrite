---
"@sheetwrite/charts": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Chart text, borders and colors are Excel's. Labels, the legend and data labels are 9 pt grey (`--sheetwrite-color-text-secondary`, #595959 on white), the title 14 pt and axis titles 10 pt, and data labels have no outline. The chart area has a thin grey border unless its format sets another. `ChartDefinition.text`, `titleText` and `legendText`, `ChartAxis.text` and `ChartDataLabels.text` (`ChartText`: size in points, color, bold, italic) set the fonts, as Home › Font does on a selected chart element; the Format pane has a Font section for the chart area, the new Chart Title element, the axes, the legend and the data labels.

Automatic series colors follow the workbook theme's accents, then Excel's darker and lighter variations of them past the sixth series. XLSX import keeps the theme part's colors in `WorkbookSnapshot.workbook.themeColors` (`WorkbookThemeColors`); a workbook without them draws Excel's default Office theme, `--sheetwrite-chart-default-1` to `-6`. Hosts recolor charts with `--sheetwrite-chart-1` to `-6`, which the stylesheet no longer declares. Export writes each chart's text as `c:txPr`, the grey gridlines, axis lines and chart area border, and a theme part for `themeColors` when no theme part was kept, so Excel draws the chart as Sheetwrite does.
