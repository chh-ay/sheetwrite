import type {
  ChartEdgeReserve,
  ChartRef,
  ChartRenderer,
  MountedChart,
  Store,
} from "@sheetwrite/core";

import { renderChartSvg } from "./chart-svg.js";
import type { ChartViewCache } from "./view-cache.js";

/**
 * The SVG chart renderer over one view cache of `store`, which it disposes
 * with itself. All mounted charts share the cache and draw in the workbook
 * theme's colors. A chart redraws after a chart-change event names it, or
 * after a resize, at most once per animation frame. Scrolling never redraws
 * a chart.
 *
 * This module is the chart drawing code the charts add-on loads lazily. It
 * shares no module of this package with the add-on's eager code (the add-on
 * passes its view cache in), and the root entry does not re-export it, so a
 * bundler has no module in common to place it beside in the page's initial
 * chunks.
 */
export function createSvgChartRenderer(views: ChartViewCache, store: Store): ChartRenderer {
  const mounted = new Set<MountedChart>();

  return {
    mount(host, chart, size) {
      // Frames come from the host's own window, which differs from the global one inside an iframe.
      const host_window = host.ownerDocument.defaultView ?? globalThis;
      let width = size.width;
      let height = size.height;
      let reserved: ChartEdgeReserve | undefined;
      let frame: number | null = null;

      const draw = (): void => {
        frame = null;
        const view = views.get(chart);
        if (view)
          host.replaceChildren(
            renderChartSvg(
              view,
              { width, height },
              {
                document: host.ownerDocument,
                themeColors: store.getWorkbook().themeColors,
                reserve: reserved,
              },
            ),
          );
        else host.replaceChildren();
      };

      // Edits and resizes can arrive many times in one frame; the chart only needs the last state.
      const schedule_draw = (): void => {
        if (frame === null) frame = host_window.requestAnimationFrame(draw);
      };

      const is_this_chart = (other: ChartRef): boolean =>
        other.sheet === chart.sheet && other.id === chart.id;
      const unsubscribe = views.subscribe((event) => {
        if (event.charts.some(is_this_chart)) schedule_draw();
      });

      draw();

      const handle: MountedChart = {
        resize(next_width, next_height) {
          if (next_width === width && next_height === height) return;

          width = next_width;
          height = next_height;
          schedule_draw();
        },
        reserve(edges) {
          if (edges.top === reserved?.top && edges.bottom === reserved.bottom) return;

          reserved = edges;
          schedule_draw();
        },
        dispose() {
          if (!mounted.delete(handle)) return;

          if (frame !== null) host_window.cancelAnimationFrame(frame);
          frame = null;
          unsubscribe();
          host.replaceChildren();
        },
      };
      mounted.add(handle);
      return handle;
    },
    dispose() {
      for (const handle of [...mounted]) handle.dispose();
      views.dispose();
    },
  };
}
