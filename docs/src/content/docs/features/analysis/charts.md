---
title: Charts
headTitle: Spreadsheet charts in JavaScript
description: "Add column, bar, line, area, pie, doughnut, scatter, radar and combo charts that redraw when their cells change, and place, move and edit them in the grid."
---

A chart reads cell ranges and redraws when they change, whether by an edit, a
formula, a spill or a pivot. It belongs to a sheet and floats over its cells.

## Add the charts package

Core keeps the chart definitions, and `@sheetwrite/charts` draws them. Install
it and pass `chartsAddon()` to `initSheetwrite({ addons })` before you create
grids. Grids created before that draw each chart as a frame with its title.

```sh verify title="Install the charts package"
npm install @sheetwrite/charts
```

Without the package, the document still keeps, saves, undoes and synchronizes
charts, and each one shows as a plain frame with its title. The commands that
make and edit charts come with the add-on too: **Insert › Chart**,
**PivotChart**, the **Chart Design** tab, the chart panel, and a chart's **Edit
chart**, **Format Chart Area…** and **Chart Elements**. Without it a chart's
menu holds only **Delete chart**. Grids that have no charts do not load chart
code.

## Draw a line chart

```ts prelude="core" partial="requires a grid created after initSheetwrite({ addons: [chartsAddon()] }), with month names in A2:A4 and revenue in B2:B4" title="A line chart of three months"
grid.setChart({
  id: "revenue",
  kind: "line",
  title: "Revenue",
  anchor: { row: 0, col: 3, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  series: [{
    nameRange: { sheet: "s", start: { row: 0, col: 1 }, end: { row: 0, col: 1 } },
    values: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 3, col: 1 } },
    categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } },
  }],
});
```

<div class="sw-grid-result" data-caption="The cells the chart reads: edit B3 and the line redraws">

| Month | Revenue |
| --- | --- |
| Jan | 120 |
| Feb | 95 |
| Mar | 140 |

</div>

[Try it live: a chart over a pivot of two years of orders](/showcases/analysis/).

<details>
<summary>Full setup</summary>

```ts compile runnable title="A grid with three months of revenue and a line chart"
import { chartsAddon } from "@sheetwrite/charts";
import { createGrid, initSheetwrite, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (!host) throw new Error("Missing #grid host");
host.style.height = "360px";

// Without the charts add-on a chart shows as a frame with its title.
await initSheetwrite({ addons: [chartsAddon()] });

const workbook: Workbook = {
  activeSheet: "s",
  sheets: [{ id: "s", name: "Sales", rowCount: 4, columns: [
    { key: "month", header: "Month", width: 96, type: "text" },
    { key: "revenue", header: "Revenue", width: 96, type: "number" },
    // The chart floats over columns D to H, so the sheet must have them.
    ...["c", "d", "e", "f", "g", "h"].map((key) => ({ key, header: "", width: 96, type: "text" as const })),
  ] }],
};
const grid = createGrid(host, {
  workbook,
  data: { rowCount: 4, columns: {
    month: ["Month", "Jan", "Feb", "Mar"],
    revenue: ["Revenue", 120, 95, 140],
  } },
});

const result = grid.setChart({
  id: "revenue",
  kind: "line",
  title: "Revenue",
  anchor: { row: 0, col: 3, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  series: [{
    nameRange: { sheet: "s", start: { row: 0, col: 1 }, end: { row: 0, col: 1 } },
    values: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 3, col: 1 } },
    categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } },
  }],
});
if (result.status !== "applied") throw new Error("The chart was not added");
```

</details>

## Define a chart

Commit the complete definition with `setChart(chart, sheet?)`. A second call
with the same `id` on the same sheet replaces the chart. Each call is one undo
step and returns the transaction result, so a rejected chart reports why.

| Field | Meaning |
| --- | --- |
| `id` | A stable ID, unique on its sheet. |
| `kind` | `column`, `bar`, `line`, `area`, `pie`, `doughnut`, `scatter` or `radar`. |
| `grouping` | `stacked` or `percentStacked`: the Stacked and 100% Stacked types of a column, bar, line or area chart. Each series stacks on the ones before it, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Absent is Clustered, or a plain line or area. |
| `radarFilled` | `true` is Filled Radar: each series of a radar chart is a filled shape. See [Radar charts](#radar-charts). |
| `title` | Text above the chart. Without it, the chart has no title. |
| `axes` | `{ xTitle, yTitle, multiLevelLabels, x, y }`: the axis titles, `false` to draw category levels in one row, and the format of the horizontal (`x`) and vertical (`y`) axis. A combo chart adds its secondary axes: `y2`, `x2`, `y2Title` and `x2Title`. See [Format a chart](#format-a-chart) and [Combo charts](#combo-charts). |
| `legend` | `none`, `top`, `right`, `bottom`, `left` or `topRight` (Top Right). |
| `anchor` | The top-left cell (`row`, `col`), the offset from that cell, and the size, all in CSS pixels. |
| `series` | One entry for each series: `values`, optional `categories`, a `name` or a `nameRange`, and its format. In a column, line or area chart a series can have its own `kind`, `grouping` and `secondaryAxis`; see [Combo charts](#combo-charts). |
| `pivot` | The ID of a pivot on the same sheet. The chart then shows that pivot, as an Excel PivotChart does, and `series` is empty. See [Charts over pivots](#charts-over-pivots). |
| `pivotValues` | With `pivot`, the value fields to plot, by position in the pivot's `values`. Without it, the chart plots every value field. |
| `dataLabels`, `colors`, `style`, `legacyStyle`, `chartArea`, `plotArea` | The chart's format. See [Format a chart](#format-a-chart). |

Ranges can be on any sheet. A pie chart draws the first series, and a
doughnut chart a ring per series, the first innermost, as in Excel. Neither
shows labels unless the chart has data labels.
Scatter charts use numeric categories as x values.

- `getCharts(sheet?)` returns copies of the definitions.
- `removeChart(id, sheet?)` removes a chart as one undo step.
- `selectChart(id, sheet?)` selects a chart, and `null` clears the selection.

Limits: 100 charts on a sheet, 32 series in a chart, and 10,000 points in a
source range. A longer range draws its first 10,000 cells and shows a note.

### Combo charts

A combo chart draws some series as columns, some as lines and some as areas,
and can read some on a secondary value axis at the right, as Excel's combo
charts do. It is a `column`, `line` or `area` chart whose series set these
fields:

| Series field | Excel | Value |
| --- | --- | --- |
| `kind` | Change Chart Type › Combo › Chart Type | `column`, `line` or `area`. Absent is the chart's `kind` and `grouping`. A line series with a `marker` is Line with Markers. |
| `grouping` | The Stacked types in that list | `stacked` or `percentStacked`, for a series with its own `kind`. |
| `secondaryAxis` | Secondary Axis, or Format Data Series › Plot Series On | `true` reads the values on the secondary vertical axis. |

The series of one kind on one axis form one plot, as Excel's chart groups do,
and take the Stacked type of the plot's first series. As in Excel:

- Areas draw behind columns, and columns behind lines, whichever axis each
  reads; the legend lists them in that order. A stacked plot's series run
  bottom up in a legend at the side.
- Columns keep the categories between the tick marks, so an area or a line
  starts in the middle of the first category.
- The secondary vertical axis has its own scale, from the values of the
  series on it, and its labels at the right. `axes.y2` formats it as `axes.y`
  formats the primary one; it has no gridlines unless `majorGridlines` is
  `true`. With `hidden: true`, Excel's deleted secondary axis, its series read
  the primary axis, whose scale then spans them too.
- `axes.x2` is the secondary horizontal axis, which Excel deletes until Chart
  Elements › Axes › Secondary Horizontal is checked. With `hidden: false` it
  draws the category labels again over the plot.
- `axes.y2Title` and `axes.x2Title` title the secondary axes, at the right
  and over the plot.

```ts prelude="core" partial="requires a grid created after initSheetwrite({ addons: [chartsAddon()] }), with quarters in A2:A5, revenue in B2:B5 and a margin in C2:C5" title="Clustered Column - Line on Secondary Axis"
grid.setChart({
  id: "revenue-margin",
  kind: "column",
  anchor: { row: 0, col: 4, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  axes: { y2: { numberFormat: "0%" }, y2Title: "Margin" },
  series: [
    {
      values: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 4, col: 1 } },
      categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 4, col: 0 } },
    },
    {
      values: { sheet: "s", start: { row: 1, col: 2 }, end: { row: 4, col: 2 } },
      categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 4, col: 0 } },
      kind: "line",
      secondaryAxis: true,
    },
  ],
});
```

### Radar charts

A radar chart draws a spoke for each category, from the top and clockwise,
and each series as a closed line through its values, as Excel's Insert ›
Radar does. Excel has three types:

| Excel type | Definition |
| --- | --- |
| Radar | `kind: "radar"`; its series have no `marker`, or `symbol: "none"`. |
| Radar with Markers | `kind: "radar"`, every series with a `marker` other than None; `{}` is Excel's automatic circle. |
| Filled Radar | `kind: "radar"` and `radarFilled: true`; each series is a shape in its `fill`, a later one over an earlier one. |

As in Excel:

- The value axis runs from the centre out, with a polygon gridline at each
  major unit and its labels up the first category's spoke. It ends at the
  first major unit past the data, without the headroom of other kinds, and
  `axes.y` sets its bounds, unit, number format, gridlines and labels.
- The category labels sit past the corners of the outer polygon.
  `axes.x.reverse` runs the categories anticlockwise, and `axes.x.hidden`
  removes their labels, not the web.
- A radar has no axis titles, data table or smoothed lines; Chart Elements
  and the Format pane leave them out.

```ts prelude="core" partial="requires a grid created after initSheetwrite({ addons: [chartsAddon()] }), with six measures in A2:A7 and two products' scores in B2:C7" title="Radar with Markers"
grid.setChart({
  id: "scores",
  kind: "radar",
  legend: "top",
  anchor: { row: 0, col: 4, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  series: [1, 2].map((col) => ({
    values: { sheet: "s", start: { row: 1, col }, end: { row: 6, col } },
    categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 6, col: 0 } },
    marker: {},
  })),
});
```

## Format a chart

Every format field is optional; without it, the chart keeps Excel's
automatic format. The names follow Excel's Format pane.

| Field | Excel | Value |
| --- | --- | --- |
| `colors` | Chart Design › Change Colors | `colorful2` to `colorful4`, `monochromatic1` to `monochromatic13`. Without it, Colorful Palette 1. |
| `style` | Chart Design › Chart Styles | The ID of the chart's Office chart style, such as 201, as Excel's Chart Style part names it. XLSX keeps it as it is. |
| `legacyStyle` | — | The chart's `c:style`, 1 to 48, which XLSX keeps as it is. |
| `dataLabels` | Chart Elements › Data Labels | `{ value, category, seriesName, percent, position, numberFormat }`; every series shows them. |
| `dataTable` | Chart Elements › Data Table | `{ legendKeys, horizontalBorders, verticalBorders, outline }`: the values in a table under the plot area, a column per category and a row per series, which replaces the category labels. Column, bar, line and area charts only. Absent borders are drawn. XLSX writes and reads it as `c:dTable`. |
| `gapWidth`, `overlap` | Format Data Series › Series Options › Gap Width, Series Overlap | Percentages of a bar's width for column and bar charts: 0 to 500, and -100 to 100. Absent is Excel's 219 and -27, or 150 and 100 on a stacked chart. |
| `legendOverlay` | Format Legend › Show the legend without overlapping the chart, cleared | `true` draws the legend over the plot area, which keeps its size. XLSX writes it as `c:overlay`. |
| `deletedLegendEntries` | Select a legend entry, then Delete | Series indices (slice indices on a pie) whose entries the legend leaves out. The Format Legend pane lists a check box per series. XLSX writes `c:legendEntry` with `c:delete`, numbered by place in the legend as Excel does: bottom up on a clustered bar chart, in a stacked column, line or area chart's legend at the side, and plot by plot in a combo chart. |
| `holeSize` | Format Data Series › Series Options › Doughnut Hole Size | 1 to 90% of a doughnut's radius; absent is Excel's 75%. XLSX writes it as `c:holeSize`. |
| `chartArea`, `plotArea` | Format Chart Area, Format Plot Area | `{ fill, line }`: the Fill and the Border. |
| `axes.x`, `axes.y`, `axes.x2`, `axes.y2` | Format Axis, Gridlines | `{ min, max, majorUnit, numberFormat, majorGridlines, minorGridlines, reverse, hidden, onTickMarks, type, labelPosition }`. `reverse` is Categories in reverse order, on the category axis; `hidden` deletes the axis (Chart Elements › Axes); `onTickMarks` is Axis position › On tick marks, the default for area charts; `type` is Axis Type, `text` or `date`, absent Automatic, which makes dates a date axis. `labelPosition` is Format Axis › Labels › Label Position: `low` or `high` puts the labels at that end of the axis the axis crosses, `none` draws none, and absent is Next to Axis, where category labels follow the axis line at zero. A bar chart's categories run from the bottom up, as in Excel. |
| `series[n].fill`, `series[n].line` | Format Data Series › Fill and Border (or Line) | A fill color; `{ color, width, dash, compound, cap, join }` for the line. Compound types are `single`, `double`, `thickThin`, `thinThick` and `triple`; caps `flat`, `square` and `round`; joins `round`, `bevel` and `miter`. A line series draws 2.25 pt with round caps and joins by default, as in Excel. |
| `series[n].smooth` | Format Data Series › Line › Smoothed line | `true` draws a line or scatter series in curves. |
| `series[n].marker` | Format Data Series › Marker | `{ symbol, size, fill, line }`, for line, scatter and radar charts: `{}` is Automatic, `symbol: "none"` is None, and `fill` and `line` are the marker's Fill and Border. |
| `series[n].dataLabels` | Format Data Labels of one series | As `dataLabels`; it replaces the chart's labels for that series. |

- A color is `#rrggbb`, or a theme color `accent1` to `accent6`, which
  follows the theme. `none` is Excel's No fill (or No line).
- Line widths are in points, from 0 to 1584. Dash types are `solid`,
  `roundDot`, `squareDot`, `dash`, `dashDot`, `longDash`, `longDashDot` and
  `longDashDotDot`.
- Marker symbols are `none`, `circle`, `square`, `diamond`, `triangle`, `x`,
  `star`, `dash`, `dot` and `plus`; sizes are whole points from 2 to 72.
- Label positions follow the kind, as in Excel: `center`, `insideEnd`,
  `insideBase` and `outsideEnd` for columns and bars; `center`, `left`,
  `right`, `above` and `below` for lines and scatter; `center`, `insideEnd`,
  `outsideEnd` and `bestFit` for pies. `percent` applies to pie and doughnut
  charts.
- `min`, `max` and `majorUnit` apply to value axes, which both axes of a
  scatter chart are. Without `majorGridlines`, the value axis has major
  gridlines and the category axis has none.

```ts prelude="core" partial="requires a grid created after initSheetwrite({ addons: [chartsAddon()] }), with month names in A2:A4 and revenue in B2:B4" title="A formatted column chart"
grid.setChart({
  id: "revenue",
  kind: "column",
  anchor: { row: 0, col: 3, offsetX: 0, offsetY: 0, width: 480, height: 288 },
  colors: "monochromatic1",
  dataLabels: { value: true, position: "outsideEnd" },
  axes: { y: { min: 0, max: 200, majorUnit: 50, numberFormat: "#,##0" } },
  series: [{
    values: { sheet: "s", start: { row: 1, col: 1 }, end: { row: 3, col: 1 } },
    categories: { sheet: "s", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } },
    fill: "#1f6fd1",
    line: { color: "none" },
  }],
});
```

The chart draws each format. Palettes and the theme colors `accent1` to
`accent6` follow the workbook theme, as in Excel (see [Colors](#colors)). Data
labels join their parts with commas, as Excel does; a series with more points
than the plot has pixels draws no labels.

Chart text is Excel's: 9 pt grey labels, legend and data labels, a 14 pt title
and 10 pt axis titles. `text` sets the font of all of the chart's text, and
`titleText`, `legendText`, an axis's `text` and the data labels' `text` set
one element's, as Home › Font does on a selected element in Excel. Each
`ChartText` has a `size` in points, a `color`, `bold` and `italic`; the Format
pane's Font section edits them.

XLSX export writes these as Excel's own chart XML, with a Chart Colors part for
the palette, and the import reads them back.

## What the chart shows

- Text, booleans, errors and empty cells are gaps, not zeros.
- Axis labels use the number format of the source cells.
- A deleted source range becomes `#REF!`, and the chart shows a note.
- A series's `values` or `categories` can be its own points instead of a
  range, as Excel's Select Data takes an array constant such as `={1,2,3}`:
  `values: [1, null, 3]` (`null` is a gap), `categories: ["Mon", "Tue", "Wed"]`.
  They stay as they are when rows or columns move, and the chart panel shows
  them as an array constant.
- Dense line, area and scatter series are thinned to the lowest and highest
  value in each horizontal pixel, so a 10,000-point series stays fast.
- A column or bar chart with more categories than pixels along its category
  axis draws each series as one shape that holds all its bars, so a
  10,000-point series adds one element to the page instead of 10,000.
- Screen readers announce a chart by its title and kind. The chart image inside
  it has a description that lists the series.

### Multi-level category labels

A category range of several columns holds one category level per column, as
in Excel ([Change the display of chart axes](https://support.microsoft.com/en-us/office/change-the-display-of-chart-axes-422c97af-1483-4bad-a3db-3a9ef630b5a9),
"Multi-level Category Labels"). The last column labels each point, and each
column to its left is an outer level. When the values run along a row, the
category range has one level per row, and the last row is the inner level.

| Region | Segment | Amount |
| --- | --- | --- |
| East | Retail | 10 |
| | Online | 7 |
| West | Retail | 4 |
| | Online | 11 |

With categories A2:B5 and values C2:C5, the chart draws Retail, Online,
Retail, Online on the first row of labels, and East and West once each on the
second row, centered under their groups. A blank cell continues the group
above it; a filled cell starts a new group, also when it repeats the label
above. Lines divide the categories through the first row and the groups
through every row.

- Inner labels that do not fit their band turn to read upward. When they
  still overlap, only every n-th inner label is drawn. Outer labels wrap
  within their group.
- In a bar chart, the levels stand in columns left of the plot, and outer
  labels read upward, as in Excel.
- `axes.multiLevelLabels: false` draws one row of labels, as Excel does when
  Format Axis › Multi-level Category Labels is cleared: each label is the text
  of its levels from the outside in, such as `East Retail`. The Chart panel
  shows the **Multi-level category labels** check box when the categories
  have levels.
- Pie and doughnut charts name each slice from the outside in.
- Scatter charts read the categories as x values, so they have no levels.

## Insert and edit in the grid

Grids with the ribbon and the charts add-on have **Insert › Charts › Chart**. Its face makes a column chart
from the selection, and its menu makes any of the eight kinds, the Stacked
or 100% Stacked type of a column, bar, line or area chart, Radar with
Markers or Filled Radar, or a combo chart. A new radar chart has its legend
at the top, as in Excel.
The combo types are Excel's Insert › Combo Chart presets, **Clustered Column -
Line**, **Clustered Column - Line on Secondary Axis** and **Stacked Area -
Clustered Column**, which give the second half of the series (rounded down)
their own type at a gap width of 150% and no overlap, and **Custom
Combination**, which starts as Clustered Column - Line. A combo chart needs
two series, as in Excel. With the active
cell in a pivot, it makes a PivotChart of that pivot instead, as Excel does; see
[Charts over pivots](#charts-over-pivots). Otherwise the selection is split as
Excel splits it:

- The leading columns and the first row are labels when they hold text or
  dates; several label columns are levels of the categories. Numbers under a
  text header, such as years, are values; leave the top-left cell blank to make
  them labels.
- The longer side of the values is the category axis. With more rows than
  columns, each column is a series named by its first-row label, over the
  categories in the first column; otherwise each row is a series named by its
  first-column label, over the categories in the first row.
- A selection of several ranges (Ctrl or Cmd and drag) is one table when the
  ranges have the same rows, their columns in the order you selected them, or
  the same columns, their rows in that order. Select Date, Units and Revenue
  this way, and Date gives the categories, and Units and Revenue the series.
  Ranges that do not line up are split one by one, each giving its own series.

The chart goes to the right of the selection when it fits there on screen.
Otherwise it moves inside the cells in view, beside the selection where there
is room and clear of the active cell where it can be, so a new chart never
lands off screen. The cells in view are those inside the browser window, left
of the chart panel. Where they are smaller than the chart, as on a
phone, the new chart shrinks to fit them at the same proportions, down to
160 pixels wide. The chart panel opens beside the grid, where you change the
kind, the ranges and the titles. Each change is one undo step. Its **Chart
type** section is a row of icons per family, as in Excel's Change Chart Type:
Column, Bar, Line, Area, Pie, Scatter, Radar and Combo. Each icon is named by
its tooltip and accessible name, and the checked type's full name shows under
the rows. The panel opens on the checked type; the arrow keys move through the
types and choose as they go. On a combo
chart, its **Series chart types** section has each series's **Chart Type**,
Excel's twelve column, line and area types, and **Secondary Axis**, with the
**Secondary horizontal axis** and **Secondary vertical axis** check boxes;
the Format pane lists the secondary axes as elements.

On a grid too narrow to share its width with a panel, as on a phone, the panel
would cover the new chart, so it does not open: the chart shows, selected. To
edit it, tap **Edit chart** on its frame.

Right-click a chart, or press Shift + F10 on a selected chart, for **Edit chart**,
**Format Chart Area…** and **Delete chart**. On a touch screen, where iOS opens no menu on a long
press, a selected chart shows an **Edit chart** button in its top-right corner,
and a tap on the selected chart opens its menu, as a tap on the active cell
opens the cell menu (see [Touch](/docs/features/grid/touch/#touch-gestures)).

### Format a chart by hand

As in Excel, a selected chart has three ways to change its format, each change
one undo step:

- The **Chart Elements** button (+) in its top-right corner: check boxes for
  Axis Titles (not on radar charts), Chart Title, Data Labels, Data Table (on
  column, bar, line and area charts), Gridlines and Legend, and
  **More Options…** for the Format pane.
- The **Chart Design** tab, which shows while a chart is selected: **Add Chart
  Element** (each element's choices, such as Legend › Bottom or Data Labels ›
  Outside End), **Quick Layout** (Layout 1 to 11; 1 to 10 for bars, 1 to 8 for areas, 1 to 7 for pies and 1 to 4 for radars), **Change
  Colors** (Colorful Palettes 1 to 4 and Monochromatic Palettes 1 to 13) and
  **Chart Styles** (Style 1 onward).
- The **Format** pane, from **Format Chart Area…** or **More Options…**. Its
  Element list picks the chart area, the plot area, an axis, the data labels
  or a series, and the pane shows that element's Fill, Border (Line for a
  line), Marker, Axis Options, Label Options and Number sections.

Quick Layout and Chart Styles use Excel's numbered names. What each one sets,
for each kind, is a table in `chart-design.ts`, read from Excel; Layout 5 of a
column, bar, line or area chart adds a data table with legend keys. Add Chart
Element › Data Table offers None, With Legend Keys and No Legend Keys. The
[`chart-quick-layouts-and-styles`](https://github.com/chh-ay/sheetwrite/blob/develop/docs/contributing/excel-checks/chart-quick-layouts-and-styles.md)
Excel check confirms them in Excel's gallery.

Charts sit above the cells, as in Excel: a selection or highlight under a chart
is hidden by it, while the cell editor and its tips show above. Click a chart to
select it. Drag it to move it, or drag a handle to resize it. On a read-only
grid you can select a chart, but not change it.

| Key | Action on the selected chart |
| --- | --- |
| Arrow keys | Move by one pixel |
| Shift + arrow keys | Move by one cell |
| Enter | Open the chart panel |
| Delete or Backspace | Remove the chart |
| Escape | Return to the grid |

The grid emits `chart-select` with `{ sheet, id }`, or `null`, when the
selection changes, and `chart-activate` when Enter, **Edit chart** in its menu
or the **Edit chart** button opens a chart.

## Charts over pivots

A chart with `pivot` shows the result of that pivot, as an Excel PivotChart
does ([Create a PivotChart](https://support.microsoft.com/en-us/office/create-a-pivotchart-c1b1e057-6990-4c38-b52b-8255538e7b1c)):

- The categories are the leaf row items. When the pivot has more than one row
  field, the outer row fields are the outer category levels, as in an Excel
  PivotChart: each outer item shows once, under its group. See
  [Multi-level category labels](#multi-level-category-labels).
- Each value field, for each column item, is one series. A series is named by
  its column items, as Excel's legend lists the items of the legend fields
  ([Pivot data in a PivotTable or PivotChart](https://support.microsoft.com/en-us/office/pivot-data-in-a-pivottable-or-pivotchart-b8592a65-87ee-44ec-a5c4-56c052206ab1)).
  The value field's name joins them when the pivot has more than one value
  field, and names the series alone when it has no column field.
- Subtotals and grand totals are never points, whatever the pivot's layout
  and total settings. Excel PivotCharts do not plot them either
  ([Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4838157/how-to-show-grand-totals-on-pivot-chart)).
- The chart follows the pivot's fields, filters and sort, and each edit of its
  source. Changes to an Excel PivotTable show in its PivotChart the same way
  ([Overview of PivotTables and PivotCharts](https://support.microsoft.com/en-us/office/overview-of-pivottables-and-pivotcharts-527c8fa3-02c0-445a-a2db-7794676bce96)).
- A measure point is the pivot's measure cell for the same items.
- The value axis shows the first plotted value field's number format, as its
  cells do: its own `numberFormat`, else `0.00%` for a Show Values As share
  such as % of Column Total. Excel's value axis is linked to its source in the
  same way
  ([Change the display of chart axes](https://support.microsoft.com/en-us/office/change-the-display-of-chart-axes)).

The chart keeps no values of its own. The engine calculates the pivot with a
part that [loads on demand](/docs/start/engine-families/), as soon as the workbook
has a pivot, and the chart has no series until it arrives. The code that reads pivots loads the first time such a
chart is drawn.

On a worksheet, select a cell of a pivot to show **Insert › Charts ›
PivotChart**. It adds a chart of the chosen kind over that pivot, to the right
of its output, and opens the chart panel. Its menu leaves out the combo types
and Radar with Markers: a chart over a pivot plots the values in one kind and
has no series of its own to mark. **Insert › Charts › Chart** does the
same with the active cell in a pivot: Excel makes a PivotChart, not a chart of
the selected cells, when you insert a chart from a PivotTable. A chart of the
pivot's cells would plot its grand total row and shift its points when a
filter adds or removes rows. On a dashboard, see
[PivotCharts](/docs/features/analysis/dashboards/#pivotcharts).

## Charts in XLSX files

`fromXlsxWorkbook` reads Excel charts into
`Sheet.charts`, and `toXlsxWorkbook` writes `Sheet.charts` as Excel chart
parts. Both come from `@sheetwrite/core` and need the XLSX add-on: install
`@sheetwrite/xlsx` and call `initSheetwrite({ addons: [xlsxAddon()] })`. Excel
and LibreOffice open these files with the charts shown.

| Sheetwrite | Excel chart |
| --- | --- |
| `column`, `bar` | Clustered column or bar chart; with `grouping`, Stacked or 100% Stacked |
| `line`, `area` | Standard line or area chart; with `grouping`, Stacked or 100% Stacked |
| A series's `kind`, `grouping`, `secondaryAxis`; `axes.x2`, `axes.y2` | Combo chart: a `c:barChart`, `c:lineChart` or `c:areaChart` per kind and axis, saved areas first, then columns, then lines; the secondary ones on a second pair of axes, a value axis at the right and a category axis that is deleted unless drawn |
| `pie`, `doughnut` | Pie or doughnut chart |
| `scatter` | Scatter chart |
| `radar` | Radar chart, `c:radarChart`: `c:radarStyle val="marker"` for Radar and Radar with Markers, which each series's `c:marker` tells apart, and `filled` with `radarFilled` |
| `title`, `axes`, `legend` | Chart title, axis titles, legend position |
| `series` | Series name, categories (x values in a scatter chart) and values, each one cell range or a name; categories and values can also be literal points (`c:numLit`, `c:strLit`), as Excel saves an array constant |
| `anchor` | The top-left cell, its offset and the chart size |

Imported charts read the same cells as the Excel chart, so a cell edit updates
them. An Excel chart that this table cannot hold is kept as is, unread, with an
`unsupported-feature` warning. Examples are 3-D charts, combo
charts with a bar, scatter, pie or doughnut plot, Excel PivotCharts, and
series that read several ranges. See
[Kept parts and round trips](/docs/import-export/kept-parts-and-round-trips/).

Export writes a chart over a pivot with references to the cells that hold the
pivot's values, and those values as the chart's cache:

- Over a worksheet pivot that the export writes as an Excel PivotTable, the
  chart is that table's PivotChart (`c:pivotSource`). Its ranges span the
  table's rows, as Excel's PivotCharts do, also in compact layout and with
  subtotals.
- Over a pivot whose values the export writes as cells, for example a pivot
  item on a dashboard or a pivot kept in Sheetwrite's own data, the chart reads
  those cells when the points fill them in order, as a tabular pivot without
  subtotals writes them.
- Otherwise the chart holds literal data. OOXML has no literal categories
  with levels, so a chart on a dashboard whose categories have levels gets its
  points written under it, laid out as a tabular pivot writes them, and reads
  those cells. Elsewhere, category levels have the formula `#REF!` and the
  labels in their cache.
- Category axes write `c:noMultiLvlLbl` either way, as Excel does: without
  it, Excel draws one row of labels.

Category levels are `c:multiLvlStrRef` in both directions. Sheetwrite also
saves the chart's `pivot` in its own data in the file, so the file opens in
Sheetwrite as a chart over the pivot again.

Import reads each chart part once per drawing. Further frames that show the
same part are kept as is, with the same warning. Once a sheet reaches its chart
limit, further charts are also kept as is instead of being read.

Export writes each chart's text, gridlines, axis lines and chart area border
as Excel saves them, so Excel draws them as Sheetwrite does. Import reads each
element's font from its `c:txPr`.

## Styles

Charts need `@sheetwrite/core/styles/charts.css`. The default series colors, `--sheetwrite-chart-default-1` to `--sheetwrite-chart-default-6`, are in `tokens.css`, which `grid.css` imports. The Chart panel needs `@sheetwrite/core/styles/panels.css` and `@sheetwrite/core/styles/icons.css`. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## Colors

As in Excel, series take the workbook theme's six accents in order, then
darker and lighter variations of them. An imported workbook keeps its theme's
colors in `workbook.themeColors`; a workbook without them uses Excel's default
Office theme, whose accents are `--sheetwrite-chart-default-1` to `-6`. In the
dark theme those defaults are Excel's lighter tints of the accents (Lighter 20%
for accents 1 and 3, Lighter 40% for the rest), so they keep their contrast
and the first six series stay apart. Export writes `themeColors` as the file's theme when the workbook
kept no theme part of its own.

To use your own palette whatever the workbook's theme, set
`--sheetwrite-chart-1` to `--sheetwrite-chart-6` on the grid's element.

## Live data without a grid

An app that draws its own charts can read the same live data.
`createChartViewCache(store)` from `@sheetwrite/charts` returns resolved views:
the values, categories and number formats of each series. It notifies its
listeners when a chart's data changes, and gives no notice for edits to other
cells.

A view's `chart` is the store's own definition, typed `ReadonlyChartDefinition`.
Development builds freeze it, so writing into it throws. To change a chart,
copy the definition, edit the copy and commit it with `setChart`.
