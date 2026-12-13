import type { ChartRenderer, Store } from "@sheetwrite/core";

import { createSvgChartRenderer } from "./svg-renderer.js";
import { createChartViewCache } from "./view-cache.js";

/**
 * Creates the SVG chart renderer for one store. All mounted charts share one
 * view cache. A chart redraws after a chart-change event names it, or after a
 * resize, at most once per animation frame. Scrolling never redraws a chart.
 *
 * @example
 * ```ts
 * import { createChartRenderer } from "@sheetwrite/charts/svg";
 * import type { ChartRef, Store } from "@sheetwrite/core";
 *
 * function showChart(store: Store, host: HTMLElement, chart: ChartRef) {
 *   const renderer = createChartRenderer(store);
 *   const mounted = renderer.mount(host, chart, { width: 320, height: 200 });
 *   return () => {
 *     mounted.dispose();
 *     renderer.dispose();
 *   };
 * }
 * ```
 */
export function createChartRenderer(store: Store): ChartRenderer {
  return createSvgChartRenderer(createChartViewCache(store), store);
}
