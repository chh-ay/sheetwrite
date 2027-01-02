# @sheetwrite/charts

## 0.9.0

### Minor Changes

- [#2217](https://github.com/chh-ay/sheetwrite/pull/2217) [`c837dfc`](https://github.com/chh-ay/sheetwrite/commit/c837dfcbe83e7e58eaeecf6961b0c38d3f96d853) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid shows numbers and dates with the same rules as `TEXT`, Find and CSV files, and more number formats look as they do in Excel:
  
  - A format without a digit before the point shows the whole part: 2.5 in `.0` is `2.5`. It was `.5`.
  - Excel's Long Date shows `January 1`, not `January 01`. `[$-F800]` and `[$-F400]` show the long date and the long time of the column's `numberLocale`.
  - With three sections and a condition in the first, the second takes the negative numbers and the third the rest.
  - A General number in a narrow column shortens as in Excel, which counts characters instead of measuring them. A small number shows in full when it fits: `0.00001`.
  - A percentage such as `1999%` reads as 19.99 exactly, in cells of a CSV file, in `VALUE` and in conditions.
  - A new number format or `numberLocale` of a column shows at once, not only after the next change of the layout.
  
  **Breaking:** `formatNumber`, and `renderChartSvg` of `@sheetwrite/charts/svg`, need a loaded engine. Call `await initSheetwrite()` once before you use them; until then they throw an error that says so. The React, Vue and Svelte components load the engine when they mount.
  
  ```ts
  import { renderChartSvg } from "@sheetwrite/charts/svg";
  import { formatNumber, initSheetwrite } from "@sheetwrite/core";
  
  await initSheetwrite(); // new: once, before the first call
  formatNumber(1234.5, "#,##0.00");
  renderChartSvg(view, { width: 320, height: 200 });
  ```
  
  **Breaking:** `¤` in a number format shows as `¤`, as in Excel. It showed `$`. Write the currency sign you want, such as `[$€-407]`.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotCharts made in Excel open as charts over their pivot. They follow the pivot's filters, sorting and source, can be edited, keep Excel's colors and combo types, and export as PivotCharts again. A chart can show a pivot on any sheet, not only its own (`ChartDefinition.pivot`), and the new `pivotSeries` gives single series of such a chart their own format, which stays with its item. Exporting a snapshot with a chart over a pivot now writes the chart's values; before, only an export from a grid or a store did.

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.9.0

## 0.8.1

### Patch Changes

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.
- Updated dependencies: @sheetwrite/core@0.8.1

## 0.8.0

### Minor Changes

- [#1776](https://github.com/chh-ay/sheetwrite/pull/1776) [`7fb30d3`](https://github.com/chh-ay/sheetwrite/commit/7fb30d3d08f062ce3e375e81501d8dab753af014) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes get Excel's Format Axis › Labels › Label Position (`ChartAxis.labelPosition`: `low`, `high` or `none`; absent is Next to Axis). Low and High move an axis's labels to that end of the axis it crosses, so a bar or column chart with negative values can keep its category labels clear of the bars, and None hides the labels but keeps the axis line. XLSX reads and writes it as `c:tickLblPos`; before, a workbook that set Low, High or None drew its labels next to the axis.

- [#1792](https://github.com/chh-ay/sheetwrite/pull/1792) [`8e225eb`](https://github.com/chh-ay/sheetwrite/commit/8e225eb799a23c88eadf0c46ee122a2c3961192e) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's combo charts. In a column, line or area chart each series can take its own chart type (`ChartSeries.kind`: `column`, `line` or `area`, with its own `grouping`) and read a secondary value axis (`ChartSeries.secondaryAxis`). The series of one kind on one axis form one plot; plots draw areas behind columns behind lines, and the legend lists them in that order. The secondary vertical axis has its own scale and Format Axis options (`axes.y2`, `axes.y2Title`); deleting it puts its series on the primary axis, as in Excel, and `axes.x2` with `hidden: false` draws the secondary horizontal axis over the plot. Insert › Charts › Chart lists Excel's Insert › Combo Chart presets (Clustered Column - Line, Clustered Column - Line on Secondary Axis, Stacked Area - Clustered Column) and Custom Combination, each with its own icon; the chart panel sets each series's chart type and axis, and the Format pane formats the secondary axes. XLSX reads and writes them as Excel's plots on two pairs of axes, so an Excel combo chart imports and Excel opens Sheetwrite's combo charts as the same chart. `chartPlots`, `chartLegendOrder` and `isComboChart` are new in `@sheetwrite/core/codec`.

- [#1701](https://github.com/chh-ay/sheetwrite/pull/1701) [`2864bd3`](https://github.com/chh-ay/sheetwrite/commit/2864bd306cf8561549b501914aac13f8cf4e4713) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts take Excel's data table. Chart Elements › Data Table and Add Chart Element › Data Table (None, With Legend Keys, No Legend Keys) show the values in a table under the plot area of a column, bar, line or area chart, a column per category and a row per series, drawn as Excel draws it. Quick Layout 5 adds one with legend keys. The new `dataTable` field holds it, with its legend keys and its horizontal, vertical and outline borders, and XLSX writes and reads it as `c:dTable`.

- [#1558](https://github.com/chh-ay/sheetwrite/pull/1558) [`47a0769`](https://github.com/chh-ay/sheetwrite/commit/47a0769104823e68356edca0808660bb7faea378) Thanks [@chh-ay](https://github.com/chh-ay)! - `renderChartSvg` draws a chart's format ([#1381](https://github.com/chh-ay/sheetwrite/issues/1381)): the Change Colors palette, each series's fill, line and markers, data labels at their Label Position, axis bounds, major unit, number format and major and minor gridlines, and the chart and plot area fills and borders. Theme colors `accent1` to `accent6` read `--sheetwrite-chart-1` to `--sheetwrite-chart-6`, so formatted charts follow the light and dark themes. A chart without a format draws as before.

- [#1813](https://github.com/chh-ay/sheetwrite/pull/1813) [`55ed695`](https://github.com/chh-ay/sheetwrite/commit/55ed69516a1f3c23eb34b0ecef2ae6a3ca9ef2d3) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's radar charts. `ChartKind` gains `radar`: a spoke per category from the top, clockwise, a polygon gridline at each value tick, the value labels up the first spoke and each series as a closed line, as Excel draws Radar. A series with a marker draws it, as Radar with Markers does, and `ChartDefinition.radarFilled` fills each series instead, as Filled Radar does. The value axis ends at the first tick past the data, Categories in reverse order run anticlockwise, and a deleted axis keeps the web. Insert › Charts › Chart lists Radar, Radar with Markers and Filled Radar, each with its own icon, and puts a new radar's legend at the top; Chart Elements and the Format pane leave out the axis titles, data table and smoothed line a radar does not have. XLSX reads and writes `c:radarChart` with `c:radarStyle`; Excel opens the files without a repair and draws them as Sheetwrite does.

- [#1765](https://github.com/chh-ay/sheetwrite/pull/1765) [`43adc47`](https://github.com/chh-ay/sheetwrite/commit/43adc47fc47dbfd1e913459c32d576c22de7d605) Thanks [@chh-ay](https://github.com/chh-ay)! - Column, bar, line and area charts get Excel's Stacked and 100% Stacked types (`ChartDefinition.grouping`: `stacked` or `percentStacked`). Each series stacks on the ones before it: bars stack positive and negative values apart, lines and areas keep a running total, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Stacked bars overlap fully at Excel's 150% gap width, their data labels sit in the middle of each bar, an area's labels sit in the middle of its band, and a stacked column, line or area chart's legend at the side lists the last series first, as Excel does. Insert › Charts › Chart and the chart panel's types list the eight new types, each with its own icon. XLSX reads and writes them as `c:grouping`, with Excel's gap width and overlap.
  
  Automatic value axes step as Excel's do: by 1, 2 or 5 times a power of ten (never 2.5), in at most 12 steps, with ticks at least 44 px apart across a bar chart's or a scatter chart's horizontal axis. A 100% stacked bar chart at Insert › Chart's size now steps by 20%, and a bar chart with a side legend by 2, as in Excel.

- [#1514](https://github.com/chh-ay/sheetwrite/pull/1514) [`821a79c`](https://github.com/chh-ay/sheetwrite/commit/821a79c27b9c8aa4849ac0159e1caf1abc7199ee) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** the chart drawing code moves to its own entry point, `@sheetwrite/charts/svg`. `renderChartSvg`, `createChartRenderer`, `ChartSize` and `ChartSvgOptions` are no longer exported from `@sheetwrite/charts`. `chartsAddon()` and `createChartViewCache` stay, and an app that installs the add-on needs no change.
  
  With every bundler, the drawing code now stays out of a page's first chunks until a grid draws a chart. Before, a build that imported `@sheetwrite/charts` from two places, such as `chartsAddon()` at startup and the package on a lazy route, could load the drawing code at startup with Vite 8 (Rolldown). The lazily loaded renderer also no longer shares the add-on's view cache module.
  
  Migration: import these names from `@sheetwrite/charts/svg`, for example `import { renderChartSvg } from "@sheetwrite/charts/svg";`. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

### Patch Changes

- [#1715](https://github.com/chh-ay/sheetwrite/pull/1715) [`155715f`](https://github.com/chh-ay/sheetwrite/commit/155715fa7449462467e16db7b8f8b226aa2d1d8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts made in Excel show their automatic titles. Excel saves a chart title or an axis title nobody typed without text and draws "Chart Title", the series name on a pie or a chart with one series, or "Axis Title"; XLSX import used to drop those titles. A chart with one series that Excel left without a title element but with `c:autoTitleDeleted val="0"` shows its series name, as in Excel. The chart title draws at Excel's 14 pt, regular weight.

- [#1732](https://github.com/chh-ay/sheetwrite/pull/1732) [`5258fcb`](https://github.com/chh-ay/sheetwrite/commit/5258fcbb98a9a0e8368aed62ba291c2bbaf0b04c) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes draw as Excel's do. An automatic value axis leaves 5% of the data's span past each end before rounding to its major unit (a maximum of 8 gets an axis to 9, as in Excel), ticks sit as close as Excel's, the category axis line is light grey, and category labels sit next to the zero line when values go negative. Area charts fill opaquely and put their points on the tick marks, edge to edge; Axis position › On tick marks (`ChartAxis.onTickMarks`) sets it on line and area charts. Dates on the category axis make a date axis that places each point by its date, a slot per day, month or year, as Excel's Automatic axis does; Axis Type (`ChartAxis.type`) picks Text axis or Date axis.
  
  Chart Elements › Axes and Quick Layouts 2, 8 and 11 delete axes (`ChartAxis.hidden`), Format Data Series › Series Options sets Gap Width and Series Overlap (`gapWidth`, `overlap`), and line charts get Excel's Quick Layout 12. XLSX writes and reads them as `c:delete`, the value axis's `c:crossBetween`, `c:gapWidth` and `c:overlap` (a bar chart without them draws at Excel's 150 and 0) and `c:dateAx` with `c:auto`.

- [#1716](https://github.com/chh-ay/sheetwrite/pull/1716) [`849ff21`](https://github.com/chh-ay/sheetwrite/commit/849ff21b91b81bda3a20e433c9d968ee7a51cf82) Thanks [@chh-ay](https://github.com/chh-ay)! - Bar charts put the first category next to the origin, at the bottom, and draw each category's first series lowest, as Excel does; their legend and data table already listed the series bottom up. Format Axis › Categories in reverse order (`ChartAxis.reverse` on the category axis) runs the categories from the far end, moving the value axis to the top of a bar chart or the right of a column, line or area chart, with the bars, legend and data table following. XLSX writes and reads it as the category axis's `c:orientation val="maxMin"`, with the value axis's `c:axPos` at the far end, as Excel saves it.

- [#1708](https://github.com/chh-ay/sheetwrite/pull/1708) [`21a8ce8`](https://github.com/chh-ay/sheetwrite/commit/21a8ce895f3ac77a90eaae1fd43de2eb57723c8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel draws an exported chart as Sheetwrite draws it. XLSX export used to leave out elements whose absence Excel reads its own way, so Excel smoothed line and scatter series, gave them automatic markers and a 3 pt line, drew a line through scatter points, drew negative bars without their fill, rounded the chart's corners and put a legend without a position on the right. The writer now writes each series's `c:smooth`, its marker (`c:symbol val="none"` on a line series without markers), its line width, no line on a scatter series without one, `c:invertIfNegative`, `c:roundedCorners`, the bar layout and the legend position Sheetwrite draws.
  
  Column and bar charts lay their bars out as Excel's default does, at a gap width of 219% and a series overlap of -27%, and a scatter series without a marker draws Excel's automatic 5 pt circle. On import, a line or scatter series without `c:marker` gets automatic markers, as Excel draws it.

- [#1556](https://github.com/chh-ay/sheetwrite/pull/1556) [`fb94e24`](https://github.com/chh-ay/sheetwrite/commit/fb94e2499298e6ac253f6c4539d60251e24a3c1b) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts can be formatted by hand in the grid, as in Excel ([#1381](https://github.com/chh-ay/sheetwrite/issues/1381)). A selected chart shows the **Chart Elements** button (+), with check boxes for Axis Titles, Chart Title, Data Labels, Gridlines and Legend. The contextual **Chart Design** tab shows while a chart is selected, with **Add Chart Element**, **Quick Layout** (Layout 1 to 11), **Change Colors** and **Chart Styles**. **Format Chart Area…** on the chart's menu, and **More Options…**, open the **Format** pane, whose Element list picks the chart area, the plot area, an axis, the data labels or a series and shows its Fill, Border or Line, Marker, Axis Options, Label Options and Number sections. Each change is one undo step. `grid.getSelectedChart()` returns the selected chart. The pane and the flyout load with the side panels, on first use.

- [#1713](https://github.com/chh-ay/sheetwrite/pull/1713) [`9ee9115`](https://github.com/chh-ay/sheetwrite/commit/9ee91153c0c7ff7b41200a3235599f4836580d3e) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart legends look and behave like Excel's. Each entry's key follows its series: a line, with the series's marker, for a line series; the marker for a scatter series; a 7 px square for columns, bars, areas and slices. Entries use Excel's 9 pt text and spacing, and a top or bottom legend that does not fit on one row wraps into centred columns of equal width. A bar chart lists its series bottom up, as its bars stack.
  
  The legend gains Excel's Top Right position (`legend: "topRight"`), Format Legend › Show the legend without overlapping the chart (`legendOverlay`), and deleted entries (`deletedLegendEntries`), all in the new Format Legend pane and in XLSX as `c:legendPos val="tr"`, `c:overlay` and `c:legendEntry`. An XLSX export of a store caches each chart series's name, categories and values, as Excel's save does; Excel applies a deleted legend entry only with the cache.

- [#1724](https://github.com/chh-ay/sheetwrite/pull/1724) [`b3e516c`](https://github.com/chh-ay/sheetwrite/commit/b3e516ca7713df95f0cfc36c0971050a5afa3d2f) Thanks [@chh-ay](https://github.com/chh-ay)! - Line and scatter series draw with Excel's defaults and offer Excel's line and marker options. A line without a width is 2.25 pt, with round caps and joins, and markers get Excel's 0.75 pt border in the series color. Format Data Series › Line adds Compound type (Simple, Double, Thick Thin, Thin Thick, Triple), Cap type, Join type and Smoothed line (`ChartLine.compound`, `cap`, `join`, `ChartSeries.smooth`); smoothed lines run in the curves Excel draws. Marker Options offers Automatic, None or Built-in with its Type and Size, and the marker gets its own Fill and Border (`ChartMarker.fill`, `line`). The Dash marker draws as Excel's short bar. XLSX writes and reads them as `a:ln`'s `cap`, `cmpd` and join element, `c:smooth` and the marker's `c:spPr`, and a line or scatter series without `c:smooth` imports smoothed, as Excel draws it.

- [#1815](https://github.com/chh-ay/sheetwrite/pull/1815) [`c09d346`](https://github.com/chh-ay/sheetwrite/commit/c09d34640c2971a8f7be00fc6c802fe5ac3d8910) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart series can hold its own points instead of reading cells, as Excel's Select Data takes an array constant such as `={1,2,3}`: `ChartSeries.values` and `categories` take a `ChartLiteral`, an array of numbers, text and `null` gaps. XLSX import reads an Excel chart whose series holds literal values or labels (`c:numLit`, `c:strLit`), which it used to drop, and export writes them back as literals.

- [#1748](https://github.com/chh-ay/sheetwrite/pull/1748) [`f167d68`](https://github.com/chh-ay/sheetwrite/commit/f167d68d63224af27f31132c15a58cc79ef3ddda) Thanks [@chh-ay](https://github.com/chh-ay)! - Pie and doughnut charts draw as Excel's do. A pie shows no automatic percentage labels; only data labels put text on its slices. Pies and doughnuts leave Excel's margin inside the plot area, so they draw at Excel's size, and their slices have Excel's 1.5 pt border in the background color, which the XLSX export writes in each `c:dPt` (`CHART_AUTOMATIC_SLICE_BORDER_POINTS`). A doughnut draws a ring per series, the first innermost, around Excel's 75% hole. Format Data Series › Series Options › Doughnut Hole Size (`ChartDefinition.holeSize`, 1 to 90%) sets the hole, and XLSX reads and writes it as `c:holeSize`.

- [#1741](https://github.com/chh-ay/sheetwrite/pull/1741) [`e98fd79`](https://github.com/chh-ay/sheetwrite/commit/e98fd79085ffe76578c6e284c3c8b2aaf312d942) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart text, borders and colors are Excel's. Labels, the legend and data labels are 9 pt grey (`--sheetwrite-color-text-secondary`, [#595959](https://github.com/chh-ay/sheetwrite/issues/595959) on white), the title 14 pt and axis titles 10 pt, and data labels have no outline. The chart area has a thin grey border unless its format sets another. `ChartDefinition.text`, `titleText` and `legendText`, `ChartAxis.text` and `ChartDataLabels.text` (`ChartText`: size in points, color, bold, italic) set the fonts, as Home › Font does on a selected chart element; the Format pane has a Font section for the chart area, the new Chart Title element, the axes, the legend and the data labels.
  
  Automatic series colors follow the workbook theme's accents, then Excel's darker and lighter variations of them past the sixth series. XLSX import keeps the theme part's colors in `WorkbookSnapshot.workbook.themeColors` (`WorkbookThemeColors`); a workbook without them draws Excel's default Office theme, `--sheetwrite-chart-default-1` to `-6`. Hosts recolor charts with `--sheetwrite-chart-1` to `-6`, which the stylesheet no longer declares. Export writes each chart's text as `c:txPr`, the grey gridlines, axis lines and chart area border, and a theme part for `themeColors` when no theme part was kept, so Excel draws the chart as Sheetwrite does.

- [#1975](https://github.com/chh-ay/sheetwrite/pull/1975) [`094f9d0`](https://github.com/chh-ay/sheetwrite/commit/094f9d0b4b153de459e9fa18f6d782ef88c8a1fb) Thanks [@chh-ay](https://github.com/chh-ay)! - A legend label that fits shows whole: a line series named "Margin" in a top or bottom legend no longer shows as "Marg…", which a rounding error in the label's room caused.

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1915](https://github.com/chh-ay/sheetwrite/pull/1915) [`386e884`](https://github.com/chh-ay/sheetwrite/commit/386e8845bb68ce75c44631d0f704e823ac6024b7) Thanks [@chh-ay](https://github.com/chh-ay)! - A PivotChart's legend, title and plot sit clear of its field buttons, as Excel lays them out: a bottom legend no longer starts under the axis field button. Core tells a chart renderer how much of the chart's top and bottom its controls cover through the new optional `MountedChart.reserve`, and `renderChartSvg` takes the same space as its `reserve` option.
- Updated dependencies: @sheetwrite/core@0.8.0

## 0.7.4

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.4

## 0.7.3

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.3

## 0.7.2

### Patch Changes

- [#1392](https://github.com/chh-ay/sheetwrite/pull/1392) [`6853a49`](https://github.com/chh-ay/sheetwrite/commit/6853a49213584cf2171deb36ee98db43123365c1) Thanks [@chh-ay](https://github.com/chh-ay)! - Cover slow devices from the first byte to the first frame. The adapters' `fallback` now stays over the host until the grid's first frame is painted, including a worker renderer's first frame, and then fades out (at once under `prefers-reduced-motion`), so a slow device never shows an empty box between the engine loading and the grid painting. Without a `fallback`, the adapters show a built-in skeleton: static DOM and CSS with the column header bar, the row header strip, faint grid lines at the grid's own sizes, and the toolbar and sheet tab bands when they are on; `skeleton={false}` turns it off. A vanilla page calls `renderGridSkeleton(host, options)` before `initSheetwrite`, and `createGrid` removes the skeleton after its first frame. An opt-in shimmer is CSS only (`--sheetwrite-skeleton-shimmer: sheetwrite-shimmer`). A chart shows a static chart shape until the charts chunk draws it, a lazily loaded panel shows a skeleton body until its code arrives, and opening a large workbook shows a quiet "Opening workbook…" status while the host is `aria-busy`.
- Updated dependencies: @sheetwrite/core@0.7.2

## 0.7.1

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.1

## 0.7.0

### Minor Changes

- [#466](https://github.com/chh-ay/sheetwrite/pull/466) [`2800304`](https://github.com/chh-ay/sheetwrite/commit/28003040e4c0eed510d19bf960f65021bb522239) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** add-ons install through one entry point, `initSheetwrite({ engine, source, addons })`.
  
  - Core exports one `SheetwriteAddon` type: a `name`, an optional `setup(context)` hook that gives core the add-on's page-wide parts, and an optional `grid({ grid, settings })` hook that runs for each new grid and may return a cleanup that runs when that grid is destroyed.
  - `initSheetwrite` takes one options object. `engine` selects the engine (the default engine otherwise), `source` gives explicit WASM bytes or a URL, and `addons` lists add-ons. Setup runs once per add-on, in list order, after the engine loads. A name listed twice in one call rejects with `invalid-argument` before any setup runs. A name installed by an earlier call is kept, so repeated calls, as framework adapters make, change nothing. The registry code loads only when a page installs an add-on.
  - `createGrid(host, { addons: { [name]: settings } })` and `createGridFromSnapshot` pass per-grid settings to an installed add-on. Settings for a name that `initSheetwrite` did not install reject with `invalid-argument` before the grid is built. A grid hook that throws destroys the grid.
  - Each add-on package exports one factory named `<name>Addon`, and each loads its heavy code on first use:
    - `chartsAddon()` from `@sheetwrite/charts`: the SVG drawing code loads when a grid is created.
    - `xlsxAddon()` from `@sheetwrite/xlsx`: the codec loads on the first XLSX call.
    - `functionsAddon([{ metadata, implementation }])` from `@sheetwrite/core/functions`: functions given at init apply to every grid; `addons: { functions: [...] }` adds functions to one grid and replaces init functions of the same name there. Functions register when a grid is created; there is no runtime add or remove.
    - `queriesAddon({ fetchSource })` from `@sheetwrite/queries`: each grid with a `fetchSource` gets a query session, which `querySessionOf(grid)` resolves to. The engine loads in the background when such a grid is created.
    - `historyAddon()` from `@sheetwrite/core/history`: a grid with `addons: { history: { archive, authorId } }` shows Version History and Save Version.
    - `externalLinksAddon({ resolve })` from `@sheetwrite/core/external-links`: gives each grid's Edit Links panel its Update Values resolver.
  - The React, Vue and Svelte grid components take an `addons` prop with the same per-grid settings. A change to it recreates the grid, like the other options that apply at creation.
  
  Removed: the `@sheetwrite/charts/register` entry; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: `registerChartsBackend()` from `@sheetwrite/charts`; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: the `@sheetwrite/xlsx/register` entry; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `registerXlsxBackends()` from `@sheetwrite/xlsx`; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `setChartRendererFactory` and `setChartViewProviderFactory` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.charts({ views, renderer })` instead.
  Removed: `setXlsxWorkbookBackend`, `setXlsxTableImportBackend` and `setXlsxTableExportBackend` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.xlsx({ workbook, tableImport, tableExport })` instead.
  Removed: the positional arguments of `initSheetwrite(source, engine)`; use `initSheetwrite({ source, engine })` instead.
  Removed: `registerFunction` from `@sheetwrite/core/functions`; use `functionsAddon([...])` at init or `createGrid(host, { addons: { functions: [...] } })` instead.
  Removed: `unregisterFunction` from `@sheetwrite/core/functions`; use a grid created without the function instead.
  Removed: `createQuerySession` from `@sheetwrite/queries`; use `queriesAddon({ fetchSource })` and `querySessionOf(grid)` instead.
  Removed: `registerQueryCommands` from `@sheetwrite/core`; use an add-on whose `grid` hook calls `context.queryCommands(commands)` instead.
  Removed: `createHistoryCommands` from `@sheetwrite/core/history` and `GridConfig.history`; use `historyAddon()` and `createGrid(host, { addons: { history: { archive, authorId } } })` instead.
  Removed: `HistoryCommandsOptions` from `@sheetwrite/core/history`; use `HistoryAddonOptions` instead.
  Removed: `connectExternalLinks` from `@sheetwrite/core/external-links`; use `externalLinksAddon({ resolve })` instead.

- [#503](https://github.com/chh-ay/sheetwrite/pull/503) [`55bffb1`](https://github.com/chh-ay/sheetwrite/commit/55bffb17ed553f16f652aaed03f2cbd87b27970d) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts draw multi-level category labels, as Excel does ([#501](https://github.com/chh-ay/sheetwrite/issues/501)).
  
  - A category range of several rows and several columns holds one category level per column (per row when the values run along a row). The last column labels each point. `ChartSeriesView.categoryLevels` holds the outer levels, outermost first, each with `labels` and `formats`; a blank cell continues the group above it. `categories` stays the innermost level, so charts with one level do not change.
  - A chart over a pivot with more than one row field gets its outer row fields as outer levels. `categories` holds the leaf items, not the joined `East / Retail` label.
  - The renderer draws one row of labels per level: each outer label once, centered under its group, with lines between categories and groups. Crowded inner labels turn to read upward, and outer labels wrap. In bar charts the outer labels stand left of the inner labels and read upward.
  - `ChartDefinition.axes.multiLevelLabels: false` draws one row of labels, each the text of its levels from the outside in (Excel's Format Axis › Multi-level Category Labels, cleared). The Chart panel has a **Multi-level category labels** check box when the categories have levels.
  - XLSX writes category levels as `c:multiLvlStrRef` and reads them back; `c:noMultiLvlLbl` round trips. A chart over a pivot now reads the cells that hold the pivot's values, with the values as its cache: over a native worksheet PivotTable it is that table's PivotChart (`c:pivotSource`), and over a dashboard pivot item it reads the item's cells. Without such cells it keeps literal data; category levels then have the formula `#REF!` and the labels in their cache.

### Patch Changes

- [#715](https://github.com/chh-ay/sheetwrite/pull/715) [`453b5c5`](https://github.com/chh-ay/sheetwrite/commit/453b5c5a8864771c7eeb03df279b9899bb28f227) Thanks [@chh-ay](https://github.com/chh-ay)! - Bar charts and scatter charts space the labels on their horizontal value axis by the width of the widest label, so neighbouring labels no longer overlap on wide charts. A horizontal axis with long labels, such as currency amounts in millions, gets fewer ticks; on a chart too small for even that, only every n-th label is drawn, as on category axes. Scatter charts also leave room for their last x-axis label.

- [#486](https://github.com/chh-ay/sheetwrite/pull/486) [`17a6846`](https://github.com/chh-ay/sheetwrite/commit/17a6846fff10713dcc50171c9a67cd1e2a4fc997) Thanks [@chh-ay](https://github.com/chh-ay)! - The value axis uses the number format of the first series, as Excel's "linked to source" axis does. A General first series keeps General ticks when a later series is a percentage.

- [#1019](https://github.com/chh-ay/sheetwrite/pull/1019) [`c4eadd7`](https://github.com/chh-ay/sheetwrite/commit/c4eadd78d65860b9f07b4d715b27c11dab85027b) Thanks [@chh-ay](https://github.com/chh-ay)! - A column, line or area chart keeps its first and last category labels over the plot. When a label is wider than its category, the first one used to run left into the value axis's lowest label ($0). The labels shown keep one spacing along the axis.

- [#629](https://github.com/chh-ay/sheetwrite/pull/629) [`fbe3a80`](https://github.com/chh-ay/sheetwrite/commit/fbe3a80f511e792cc2d829a8eb776f5da5a7f479) Thanks [@chh-ay](https://github.com/chh-ay)! - Resolving a chart and tracking which charts a commit changes cost less. `resolveChartView` looks sheets up in the store's sheet index instead of building a map of every sheet for each chart, and `ChartView.chart` is now the store's own definition instead of a deep copy, typed with the new `ReadonlyChartDefinition` (read-only all the way down), so TypeScript rejects a write into it. Development builds (`NODE_ENV=development`) freeze it, so a write from JavaScript throws. To edit a chart, copy the definition (for example with `structuredClone`) and commit it with `setChart`. Code that passed `view.chart` where a mutable `ChartDefinition` is expected needs that copy. The change tracker marks each chart once per commit in one array instead of building per-sheet sets.

- [#1064](https://github.com/chh-ay/sheetwrite/pull/1064) [`a7203bf`](https://github.com/chh-ay/sheetwrite/commit/a7203bf0848ef54a106869e1144fc87e011a348d) Thanks [@chh-ay](https://github.com/chh-ay)! - A column or bar chart with more categories than pixels along its category axis draws each series as one path that holds all its bars, with the same geometry. A chart of three 10,000-point series redraws after an edit in a fraction of the time, because the page holds three shapes instead of 30,000 rectangles.

- [#723](https://github.com/chh-ay/sheetwrite/pull/723) [`1005f29`](https://github.com/chh-ay/sheetwrite/commit/1005f295db87041f47ceb762629bcb9160bf4e68) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes `ChartSize` and what `renderChartSvg` returns.

- [#1336](https://github.com/chh-ay/sheetwrite/pull/1336) [`412c995`](https://github.com/chh-ay/sheetwrite/commit/412c995674becd8a3d4916a3b42edb85f7eb2ea8) Thanks [@chh-ay](https://github.com/chh-ay)! - An add-on whose code chunk fails to load, for example after a dropped network request, now loads it again on the next use instead of failing for the rest of the page's life. The XLSX call that started the failed load rejects with the load error, and the next XLSX call loads the codec again. The charts add-on reports the failure with a console warning instead of an unhandled promise rejection; the chart mounted during the failed load stays empty, and the next chart loads the drawing code again.

- [#728](https://github.com/chh-ay/sheetwrite/pull/728) [`e229d06`](https://github.com/chh-ay/sheetwrite/commit/e229d066d96bef3b78f4eabf19e2d2a903d10f40) Thanks [@chh-ay](https://github.com/chh-ay)! - Scatter charts no longer draw their first x-axis label into the lowest y-axis label where the two axes meet. The first x label starts at the left edge of the plot, and is left out when it would then reach the next x label.
- Updated dependencies: @sheetwrite/core@0.7.0

## 0.6.1

### Patch Changes

- Updated dependencies [[`c29a25a`](https://github.com/chh-ay/sheetwrite/commit/c29a25a65c4ff01ae32ad89fc6b32dde4798ffde)]:
  - @sheetwrite/core@0.6.1

## 0.6.0

### Minor Changes

- b159a35: Draw charts as SVG: column, bar, line, area, pie, doughnut and scatter, with axes in the source cells' number formats, titles and a legend. Empty and non-numeric cells are gaps; a truncated or deleted source shows a note. Dense line, area and scatter series keep the lowest and highest value in each pixel, so 10,000 points draw fast. Each chart is an image named by its title and kind, and it redraws only when its own data changes. `registerChartsBackend()` now registers the renderer as well as the live views.
- d99f762: Add the optional `@sheetwrite/charts` package. `createChartViewCache(store)` gives a chart renderer the resolved data for the charts in a workbook. `get({ sheet, id })` returns the `ChartView` for a chart, or `null` when the sheet has no chart with that ID. The cache reads the cells on the first `get` only, and keeps the view until an edit changes that chart. `subscribe(listener)` tells you which charts changed. The cache removes the old views before it calls the listeners, so `get` in a listener returns the new data. Edits to other cells do not call the listener. `dispose()` stops the cache. Core does not depend on this package, and the package does not draw charts.
  
  Import `@sheetwrite/charts/register`, or call `registerChartsBackend()`, to make core's `openChartViews(store)` return these chart views. The root entry does not register anything.

### Patch Changes

- Updated dependencies [cbcf0b8]
- Updated dependencies [81e45e3]
- Updated dependencies [92dcd37]
- Updated dependencies [d99f762]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [92dcd37]
- Updated dependencies [92dcd37]
- Updated dependencies [b6f333c]
- Updated dependencies [8d70aae]
- Updated dependencies [9dc3ab1]
- Updated dependencies [03ad409]
- Updated dependencies [286ac93]
- Updated dependencies [ec8e0ee]
- Updated dependencies [0b5cc2d]
- Updated dependencies [ec8e0ee]
- Updated dependencies [78665d3]
- Updated dependencies [60590f9]
- Updated dependencies [c56a350]
- Updated dependencies [c0f9c00]
- Updated dependencies [0f36fda]
- Updated dependencies [92dcd37]
- Updated dependencies [c56a350]
- Updated dependencies [3bdb073]
- Updated dependencies [ec8e0ee]
- Updated dependencies [bcfe991]
- Updated dependencies [bcfe991]
- Updated dependencies [2984b0b]
- Updated dependencies [5308206]
  - @sheetwrite/core@0.6.0
