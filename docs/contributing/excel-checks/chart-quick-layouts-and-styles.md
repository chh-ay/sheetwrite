---
id: chart-quick-layouts-and-styles
issue: "#1381"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Chart Quick Layouts and Chart Styles (#1381)

Sheetwrite's Chart Design › Quick Layout and Chart Styles use Excel's numbered names. Microsoft publishes no definition of what each one sets, so `packages/core/src/chart-design.ts` holds, for each chart kind, what Excel 16.0.20625 gave through `Chart.ApplyLayout` and `Chart.ChartStyle`: `QUICK_LAYOUTS` and `CHART_STYLES`. This check confirms them in Excel's own gallery.

Type `Quarter`, `North`, `South` in A1:C1 and Q1, 12, 18; Q2, 27, 22; Q3, 35, 30; Q4, 41, 26 in A2:C5. Insert a clustered column chart, a line chart and a pie chart over A1:C5 (the pie over A1:B5). Use Microsoft 365 Excel, en-US, with the Office theme.

## Quick Layout

For each chart and each layout, select the chart, pick **Chart Design › Quick Layout › Layout N**, and write down whether it has a chart title, where its legend is, which axis titles it has, its data labels and their position, and whether each axis has major gridlines. Write down anything else the layout adds, such as a data table or a gap width.

Expected: each layout matches its row in `QUICK_LAYOUTS` for that kind. Excel gave bar charts 10 layouts, area charts 8 and pies 7. Layout 5 of the column, bar, line and area charts also adds a data table with legend keys, and every other layout removes it (`HasDataTable`, read back after `ApplyLayout`).

## Chart Styles

For each chart, pick each **Chart Design › Chart Styles › Style N**. Write down the style's data labels, gridlines, chart area fill (light or dark), and colors or effects it adds. Then save the workbook, unzip it and write down the `id` of `xl/charts/style1.xml` (the Chart Style part) and the `c:style` / `c14:style` values of `xl/charts/chart1.xml`.

Number of styles and Office chart style ID of Style 1, by kind; Style N's ID is Style 1's plus N − 1:

| Kind | Styles | ID of Style 1 |
| --- | --- | --- |
| Column | 14 | 201 |
| Bar | 13 | 216 |
| Line | 15 | 227 |
| Area | 11 | 276 |
| Pie | 12 | 251 |
| Doughnut | 10 | 251 |
| Scatter | 13 | 240 |

Expected: each style matches its row in `CHART_STYLES` for that kind: its data labels and their position, its legend, the value and category axes' major gridlines, and the chart area's fill. A style that fills the chart area with Accent 1 uses the theme's: Excel 16.0.20625's Office 2023 theme gave #156082, and Sheetwrite's Office 2013 theme gives #4472C4. Where a style differs, write down Excel's row; the fix is the same row in `chart-design.ts`. Also write down how many styles each kind's gallery shows.

Then open a file that Sheetwrite exported with a chart whose style is Style 3 (ID 203 on a column chart). Write down whether **Chart Styles** highlights Style 3, whether Excel shows a repair message, and what **Reset to Match Style** does: Sheetwrite writes a Chart Style part with that ID whose entries add no format of their own.
