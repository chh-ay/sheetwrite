// The chart renderer slot the charts add-on fills. Every grid reads it, to
// show its chart commands, so it holds nothing else: the chart views and
// their error (chart-backend.ts) stay out of the first load.

import type { ChartRenderer } from "./types/chart.js";
import type { ChartRendererFactory, Store } from "./types/store.js";

let chart_renderer_factory: ChartRendererFactory | null = null;

/**
 * Set the renderer that draws charts in the grid's object layer; `null`
 * removes it. Grids created later use it. Without a renderer, the grid draws
 * a plain frame with the chart title, and shows no chart editing commands.
 */
export function setChartRendererFactory(factory: ChartRendererFactory | null): void {
  chart_renderer_factory = factory;
}

/** Create the registered chart renderer for one grid, or `null` if none is registered. */
export function createChartRenderer(store: Store): ChartRenderer | null {
  return chart_renderer_factory ? chart_renderer_factory(store) : null;
}

/**
 * Whether the charts add-on gave core a renderer. Insert › Chart, Chart
 * Design, the chart panel and a chart's editing tools show only then.
 */
export function chartsInstalled(): boolean {
  return chart_renderer_factory !== null;
}
