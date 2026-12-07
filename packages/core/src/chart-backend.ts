import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type { ChartRenderer, ChartViewProvider } from "./types/chart.js";
import type { ChartRendererFactory, ChartViewProviderFactory, Store } from "./types/store.js";

let chart_view_provider_factory: ChartViewProviderFactory | null = null;
let chart_renderer_factory: ChartRendererFactory | null = null;

/** Set the chart provider that the charts add-on installs; `null` clears it. */
export function setChartViewProviderFactory(factory: ChartViewProviderFactory | null): void {
  chart_view_provider_factory = factory;
}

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
 * Design, the chart panel and a chart's editing tools show only then. Only
 * lazy chunks (the ribbon, the object layer) ask, so a grid's first load
 * carries none of this module.
 */
export function chartsInstalled(): boolean {
  return chart_renderer_factory !== null;
}

/**
 * Open cached chart views through the charts add-on. Call
 * `initSheetwrite({ addons: [chartsAddon()] })` from `@sheetwrite/charts` first.
 * Throws a `SheetwriteError` with code `"optional-backend-unavailable"` if the
 * add-on is not installed. The caller must dispose the result.
 */
export function openChartViews(store: Store): ChartViewProvider {
  if (!chart_view_provider_factory) {
    throw new SheetwriteError(
      "optional-backend-unavailable",
      "chart-view",
      errorMessage(
        "charts-addon-not-installed",
        "Sheetwrite: charts add-on not installed. Install @sheetwrite/charts and call initSheetwrite({ addons: [chartsAddon()] }) before calling openChartViews.",
      ),
      { context: { backend: "charts" }, retryable: false },
    );
  }

  return chart_view_provider_factory(store);
}
