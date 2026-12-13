---
id: chart-format
issue: "#1381"
input: "`test/fixtures/excel-checks/chart-format-sheetwrite-export.xlsx`"
result: "`chart-format-excel.xlsx`"
---

# Chart element formatting (#1381)

Sheet `Sales` holds A1:C5: `Quarter`, `North`, `South`; Q1, 12, 18; Q2, 27, 22; Q3, 35, 30; Q4, 41, 26. Sheetwrite wrote three charts over it with formats set through `ChartDefinition`:

- `Formatted columns`, a clustered column chart: **Colorful Palette 3**; data labels showing the value at **Outside End** with the format `0.0`; a chart area filled `#F2F2F2` with a 0.75 pt **Dash** border in Accent 2; a plot area with **No fill**; vertical axis bounds 0 to 50, major unit 10, format `#,##0`, with major and minor gridlines; major gridlines on the horizontal axis too. The North series is filled `#1F6FD1` with a 1.5 pt `#C2410C` border. Its Chart Style part has the ID 201 and its `c:style` is 2.
- `Formatted lines`, a line chart: **Monochromatic Palette 2**; data labels showing the value **Above**; no gridlines. The North line is a 2.25 pt **Round Dot** `#C2410C` line with 7 pt diamond markers. The South series has no markers, and its own data labels show the series name on the **Right**.
- `Formatted pie`, a pie chart: **Monochromatic Palette 9**; no legend; data labels showing the category name and percentage at **Best Fit**.

1. Open the file. Write down whether Excel shows a repair message.
2. For each chart, write down the colors of its series (or slices), its data labels and their positions, its gridlines, and its chart and plot area fills and borders.
3. Select each chart and open **Chart Design › Change Colors**. Write down which palette Excel highlights. For the column chart, also write down which **Chart Styles** entry Excel highlights.
4. Select the column chart's vertical axis and open **Format Axis**. Write down the Bounds, the Major unit and the number format code.
5. Select the line chart's North series and open **Format Data Series**. Write down the line's color, width and dash type, and the marker's built-in type and size.
6. Select the column chart and open **Format Data Labels** for its North series. Write down the Label Position and the number format code.
7. Save as `chart-format-excel.xlsx`.

Expected:

- Excel opens the file without a repair message.
- The charts look as described above, and the panes show the settings Sheetwrite wrote.
- Change Colors highlights Colorful Palette 3, Monochromatic Palette 2 and Monochromatic Palette 9. If it highlights none, or Excel's shades of the monochromatic palettes differ from Sheetwrite's, write down Excel's colors: Sheetwrite's shades follow its own steps.
- After step 7, `chart-format-excel.xlsx` still gives the column chart a Chart Style part with the ID 201 and a `c:style` (or `c14:style`) of 2 (102), and its import has `style: 201` and `legacyStyle: 2`.
- The line chart's data labels show above the points, and the South series's labels show only its name, to the right.
- After import, Sheetwrite has the same formats on the three charts.
