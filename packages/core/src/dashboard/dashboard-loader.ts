// The part of the dashboard view that a grid with the dashboards add-on
// carries: it decides WHEN the view is needed. The view (dashboard-view.ts
// and what it imports) loads as its own chunk the first time a dashboard
// sheet is active.

import { isDashboard } from "../dashboard.js";
import { lazyModule } from "../lazy-module.js";
import type { Grid } from "../types/grid.js";
import type { DashboardView } from "./dashboard-view.js";

const dashboard_view_module = lazyModule(() => import("./dashboard-view.js"));

/** Shows the dashboard view over the cells while a dashboard is the active sheet. */
export interface DashboardViewHook {
  /** Show or hide the view for the active sheet; also called when editability changes. */
  sync(): void;
  dispose(): void;
}

/** Whether the grid's active sheet is a dashboard. */
export function activeSheetIsDashboard(grid: Grid): boolean {
  const sheet = grid.getActiveSheet();
  return isDashboard(grid.store.getWorkbook().sheets.find((item) => item.id === sheet));
}

/**
 * Attach the hook to `grid`. The view covers `viewport`, the element that
 * holds the cells, so the toolbar, the side panel and the tabs stay usable.
 */
export function attachDashboardView(
  grid: Grid,
  viewport: HTMLElement,
  readOnly: () => boolean,
): DashboardViewHook {
  let view: DashboardView | null = null;
  let is_disposed = false;

  const sync = (): void => {
    const active = activeSheetIsDashboard(grid);
    if (view !== null) {
      view.show(active ? grid.getActiveSheet() : null, readOnly());
      return;
    }
    if (!active) return;

    // A failed load stays a rejected promise for the host's unhandled-rejection
    // path, and the next sync tries again.
    void dashboard_view_module.load().then((module) => {
      if (is_disposed || view !== null) return;
      view = module.mountDashboardView(grid, viewport);
      sync();
    });
  };

  // A sheet keeps its kind, so only a change of the active sheet shows or hides the view.
  const stop_sheet = grid.on("active-sheet", sync);
  sync();
  return {
    sync,
    dispose() {
      is_disposed = true;
      stop_sheet();
      view?.dispose();
    },
  };
}
