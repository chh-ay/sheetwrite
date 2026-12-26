# @sheetwrite/charts

Optional live chart views and SVG chart drawing for `@sheetwrite/core`. Core does not depend on this package.

Charts are part of the workbook document. Each sheet keeps its chart definitions in `Sheet.charts`, and the `setChart` and `removeChart` document operations change them. This package reads the resolved data for those charts and draws them as SVG in the grid.

## Install

```sh
npm install @sheetwrite/core @sheetwrite/charts
```

## Read chart views

`createChartViewCache(store)` returns one cache for one store:

```ts
import { createChartViewCache } from "@sheetwrite/charts";

const charts = createChartViewCache(store);
const view = charts.get({ sheet: "s", id: "sales" });

const unsubscribe = charts.subscribe((event) => {
  for (const chart of event.charts) redraw(charts.get(chart));
});

// When the chart surface closes:
unsubscribe();
charts.dispose();
```

- `get(chart)` returns the `ChartView` for the chart, or `null` when the sheet has no chart with that ID. The cache reads the cells on the first `get` only. The next calls return the same view until the chart changes.
- `subscribe(listener)` calls the listener when an edit changes the definition or the source cells of one or more charts. `event.charts` names those charts. Edits to other cells do not call the listener.
- The cache removes the old views before it calls the listeners, so `get` in a listener returns the new data.
- `dispose()` stops the cache. After `dispose`, `get` and `subscribe` throw.

A `ChartView` contains plain data. Each series has its values, categories, and number formats, and it shows if the source was truncated or refers to a deleted range (`#REF!`). Core reads at most `MAX_CHART_POINTS` (10,000) points for each series.

`view.chart` is the store's own definition, typed `ReadonlyChartDefinition`, and development builds freeze it. To change a chart, edit a copy from `grid.getCharts(sheet)` and commit it with `grid.setChart`.

When you replace the workbook, you get a new store. Make a new cache for the new store.

## Charts over pivots

A chart with `pivot` plots that pivot's result, as an Excel PivotChart does. The categories are the leaf row items, and each value field, measures included, is one series. Subtotals and grand totals are never points. Until the engine's `pivot` family loads, the chart has no series. On a dashboard sheet, a chart item charts a pivot the same way. See [Charts over pivots](https://www.sheetwrite.dev/docs/features/analysis/charts/#charts-over-pivots) and [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/).

## Install the add-on

Core has `openChartViews(store)`, which returns the same `get`, `subscribe` and `dispose` API. It throws until the charts add-on is installed. The add-on also sets the chart renderer, so a grid that starts with it draws its charts. Without it, a grid shows a plain frame with the chart title:

```ts
import { chartsAddon } from "@sheetwrite/charts";
import { createGrid, openChartViews } from "@sheetwrite/core";

const grid = await createGrid(host, { workbook, engine: { addons: [chartsAddon()] } });

const charts = openChartViews(grid.store);
const view = charts.get({ sheet: "s", id: "sales" });
```

Without a grid, install it with `await initSheetwrite({ addons: [chartsAddon()] })`.

The `@sheetwrite/charts` root entry installs nothing when you import it, and it does not hold the drawing code: `chartsAddon()` loads that on its own, when a grid first draws a chart.

## Draw a chart

The drawing code is its own entry, `@sheetwrite/charts/svg`. Import it only where you draw charts yourself; a page that imports it loads the drawing code with it.

`renderChartSvg(view, { width, height })` returns an `<svg>` element for one `ChartView`. It needs the loaded engine for its numbers, which a page has after `await createGrid(...)`; without a grid, call `await initSheetwrite()` once before. It draws column, bar, line, area, pie, doughnut, scatter and radar charts:

```ts
import { renderChartSvg } from "@sheetwrite/charts/svg";
import { initSheetwrite } from "@sheetwrite/core";

await initSheetwrite();
host.replaceChildren(renderChartSvg(view, { width: 320, height: 200 }));
```

- Value axes use Excel's automatic steps (1, 2 or 5 × 10ⁿ, at most 12 of them), and their labels use the number format of the source cells.
- Empty, text and error cells are gaps. Negative values go below the zero line.
- The chart shows a note when a source was truncated or refers to a deleted range (`#REF!`).
- Column, bar, line and area charts with `grouping` stack each series on the ones before it (`stacked`), or scale each category to 100% (`percentStacked`), as Excel's Stacked and 100% Stacked types do.
- Combo charts draw each series as its own `kind` (column, line or area, with its own `grouping`), areas behind columns behind lines, and a series with `secondaryAxis` against a secondary value axis at the right, formatted by `axes.y2`, as Excel's combo charts do.
- Pie charts use the first series; doughnut charts draw a ring per series, the first innermost, around a hole of `holeSize` (Excel's 75% by default). Slices show labels only with `dataLabels`.
- Scatter charts use the categories as x values when they are numbers.
- Radar charts draw the categories round from the top, clockwise (anticlockwise with `axes.x.reverse`), a polygon gridline at each value tick, and each series as a closed line with its markers, or a filled shape with `radarFilled`, as Excel's Radar, Radar with Markers and Filled Radar. Their value axis ends at the first tick past the data.
- Categories with levels (`categoryLevels`) draw one row of labels per level: each outer label once, centered under its group, with lines between categories and groups, as Excel's multi-level category labels. Crowded inner labels turn to read upward. `axes.multiLevelLabels: false` draws one row of labels, each the text of its levels from the outside in.
- Line, area and scatter series with more points than the plot has pixels keep only the lowest and highest point of each pixel column.
- The element has `role="img"`, a `<title>` with the chart title and kind, and a `<desc>` with the series names and point counts.

Series colors are Excel's: the workbook theme's accents (`ChartSvgOptions.themeColors`), or Excel's default Office theme from `--sheetwrite-chart-default-1` to `-6`, which `@sheetwrite/core/styles.css` sets for the light and dark themes. Set `--sheetwrite-chart-1` to `-6` on the grid or the page to use your own colors. Text is Excel's 9 pt grey, `--sheetwrite-color-text-secondary`.

The chart's format draws as Excel's Format pane sets it:

- `colors` picks a Change Colors palette over the first six variables, which stand for the theme's Accent 1 to 6; monochromatic palettes mix them with black or white. A color `accent1` to `accent6` reads the same variables, so it follows the theme too.
- Each series takes its `fill`, its `line` (color, width in points and dash type) and its `marker`; a scatter series draws a line only when it has one.
- `dataLabels` and a series's own `dataLabels` draw the series name, category, value and percentage, joined by commas, at their Label Position. A series with more points than the plot has pixels draws no labels.
- `axes.x` and `axes.y` set the bounds, the major unit, the tick labels' number format and the gridlines; minor gridlines split each major step in five.
- `chartArea` and `plotArea` draw a fill and a border behind the chart and the plot.

`createChartRenderer(store)` is the renderer that `chartsAddon()` gives to core. A grid uses it to draw each chart in its box. A chart draws again only when an edit changes it or its box size changes, at most once in each animation frame.
