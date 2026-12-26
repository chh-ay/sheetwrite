import type {
  ChartEdgeReserve,
  ChartRenderer,
  MountedChart,
  SheetwriteAddon,
  Store,
} from "@sheetwrite/core";

import type * as SvgRendererChunk from "./svg-renderer.js";
import { createChartViewCache } from "./view-cache.js";

let loading: Promise<typeof SvgRendererChunk> | null = null;

/**
 * Load the drawing code once; a failed load is not kept, so the next chart
 * tries again. The lazy module imports no module of this package that this
 * one imports (the view cache comes from here), so bundlers keep it out of the
 * page's initial chunks.
 */
function load_drawing_code(): Promise<typeof SvgRendererChunk> {
  loading ??= import("./svg-renderer.js").catch((error: unknown) => {
    loading = null;
    throw error;
  });
  return loading;
}

/** A chart mounted while the drawing code is missing stays empty; the next chart loads it again. */
function report_load_failure(error: unknown): void {
  console.warn("Sheetwrite: charts could not load the chart drawing code", error);
}

/**
 * The chart renderer of one grid. The SVG drawing code loads when the grid
 * creates it; a chart mounted before then draws as soon as it loads.
 */
function create_lazy_chart_renderer(store: Store): ChartRenderer {
  let renderer: ChartRenderer | undefined;
  let is_disposed = false;

  const load = () =>
    load_drawing_code().then(({ createSvgChartRenderer: create_svg_chart_renderer }) => {
      if (!is_disposed) renderer ??= create_svg_chart_renderer(createChartViewCache(store), store);
      return renderer;
    });
  load().catch(report_load_failure);

  return {
    mount(host, chart, size) {
      if (renderer) return renderer.mount(host, chart, size);

      let width = size.width;
      let height = size.height;
      let reserved: ChartEdgeReserve | undefined;
      let mounted: MountedChart | undefined;
      let is_unmounted = false;
      // A static chart shape (`.sheetwrite-chart-skeleton` in charts.css) holds
      // the frame until the drawing code arrives, so it is never an empty box.
      const skeleton = document.createElement("div");
      skeleton.className = "sheetwrite-chart-skeleton";
      skeleton.setAttribute("aria-hidden", "true");
      host.appendChild(skeleton);

      load().then(
        (ready) => {
          skeleton.remove();
          if (!ready || is_unmounted) return;
          mounted = ready.mount(host, chart, { width, height });
          if (reserved) mounted.reserve?.(reserved);
        },
        (error: unknown) => {
          skeleton.remove();
          report_load_failure(error);
        },
      );

      return {
        resize(next_width, next_height) {
          width = next_width;
          height = next_height;
          mounted?.resize(next_width, next_height);
        },
        reserve(edges) {
          reserved = edges;
          mounted?.reserve?.(edges);
        },
        dispose() {
          is_unmounted = true;
          skeleton.remove();
          mounted?.dispose();
        },
      };
    },
    dispose() {
      is_disposed = true;
      renderer?.dispose();
    },
  };
}

/**
 * The charts add-on. It makes core's `openChartViews(store)` return live chart
 * views, and grids draw their charts as SVG. Pass it to `createGrid` as
 * `engine: { addons: [chartsAddon()] }`, or to `initSheetwrite` without a grid.
 * Without it, a grid shows a plain frame with the chart title. The SVG code
 * loads when the first grid is created, not with the first chunk.
 *
 * @example
 * ```ts
 * import { chartsAddon } from "@sheetwrite/charts";
 * import { initSheetwrite, openChartViews, type Store } from "@sheetwrite/core";
 *
 * await initSheetwrite({ addons: [chartsAddon()] });
 *
 * function salesChartValues(store: Store) {
 *   const views = openChartViews(store);
 *   try {
 *     return views.get({ sheet: "sales", id: "revenue" })?.series[0]?.values ?? [];
 *   } finally {
 *     views.dispose();
 *   }
 * }
 * ```
 */
export function chartsAddon(): SheetwriteAddon {
  return {
    name: "charts",
    setup(context) {
      context.charts({ views: createChartViewCache, renderer: create_lazy_chart_renderer });
    },
  };
}
