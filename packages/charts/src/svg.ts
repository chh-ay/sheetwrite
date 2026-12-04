/**
 * `@sheetwrite/charts/svg`: the chart drawing code. `chartsAddon()` loads it on
 * its own when a grid first draws a chart; import it to draw charts yourself.
 * It is an entry of its own so that a build that also imports the package root
 * never loads the drawing code with it.
 */
export { createChartRenderer } from "./chart-renderer.js";
export { type ChartSize, type ChartSvgOptions, renderChartSvg } from "./chart-svg.js";
