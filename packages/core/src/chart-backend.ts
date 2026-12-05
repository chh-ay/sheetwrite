import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import type { ChartViewProvider } from "./types/chart.js";
import type { ChartViewProviderFactory, Store } from "./types/store.js";

let chart_view_provider_factory: ChartViewProviderFactory | null = null;

/** Set the chart provider that the charts add-on installs; `null` clears it. */
export function setChartViewProviderFactory(factory: ChartViewProviderFactory | null): void {
  chart_view_provider_factory = factory;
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
