---
id: chart-quick-layouts-and-styles
issue: "#1381"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Chart Quick Layouts and Chart Styles (#1381)

Sheetwrite's Chart Design › Quick Layout and Chart Styles use Excel's numbered names, Layout 1 to 11 and Style 1 to N. Microsoft publishes no definition of what each one sets, so `packages/core/src/chart-design.ts` holds Sheetwrite's best reading of Excel 365 in data tables. Every row below is that reading; confirm or correct each one.

Type `Quarter`, `North`, `South` in A1:C1 and Q1, 12, 18; Q2, 27, 22; Q3, 35, 30; Q4, 41, 26 in A2:C5. Insert a clustered column chart, a line chart and a pie chart over A1:C5 (the pie over A1:B5). Use Microsoft 365 Excel, en-US, with the Office theme.

## Quick Layout

For each chart and each layout, select the chart, pick **Chart Design › Quick Layout › Layout N**, and write down whether it has a chart title, where its legend is, which axis titles it has, its data labels and their position, and whether the vertical (value) axis has major gridlines. Write down anything else the layout adds, such as a data table or a gap width.

Column, bar, line, area and scatter charts (Sheetwrite uses one table for all five; write down where Excel differs by kind):

| Layout | Chart title | Legend | Axis titles | Data labels | Major gridlines |
| --- | --- | --- | --- | --- | --- |
| 1 | yes | right | none | none | yes |
| 2 | yes | top | none | value, Outside End | no |
| 3 | yes | bottom | none | none | yes |
| 4 | no | bottom | none | value, Outside End | yes |
| 5 | yes | none | vertical | none | yes |
| 6 | yes | none | vertical | none | yes |
| 7 | no | right | both | none | yes |
| 8 | yes | none | both | none | no |
| 9 | yes | right | both | none | yes |
| 10 | yes | right | none | value, default position | yes |
| 11 | no | right | none | none | no |

Pie and doughnut charts:

| Layout | Chart title | Legend | Data labels |
| --- | --- | --- | --- |
| 1 | yes | none | category and percentage, Best Fit |
| 2 | yes | top | category and percentage, Best Fit |
| 3 | no | bottom | none |
| 4 | no | none | category and percentage, Center |
| 5 | yes | none | category and percentage, Best Fit |
| 6 | yes | right | category and percentage, Best Fit |
| 7 | no | right | none |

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

What each style sets, shared by every kind up to its count:

| Style | Data labels | Major gridlines | Dark chart area |
| --- | --- | --- | --- |
| 1 | none | yes | no |
| 2 | value (pie: category and percentage) | no | no |
| 3 | none | yes | no |
| 4 | none | no | no |
| 5 | none | yes | no |
| 6 | none | yes | no |
| 7 | value | yes | no |
| 8 | none | yes | yes |
| 9 | value | no | no |
| 10 | none | yes | no |
| 11 | none | no | no |
| 12 | value | yes | yes |
| 13 | none | yes | no |
| 14 | none | yes | yes |
| 15 | none | yes | no |

Expected: each row matches what Excel does. Where it does not, write down Excel's row; the fix is the same row in `chart-design.ts`.

Then open a file that Sheetwrite exported with a chart whose style is Style 3 (ID 203 on a column chart). Write down whether **Chart Styles** highlights Style 3, whether Excel shows a repair message, and what **Reset to Match Style** does: Sheetwrite writes a Chart Style part with that ID whose entries add no format of their own.
