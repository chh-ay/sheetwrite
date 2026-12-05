// `@sheetwrite/core/dashboards`: the dashboards add-on. A dashboard sheet
// shows its items, and Insert › Dashboard adds dashboards and KPI cards.
// Dashboard sheets themselves are document data, so snapshots, sync, undo,
// XLSX and `actions.newDashboard()` work without it; only the view and these
// commands need it. A page that does not import this entry carries none of it.

import { activeSheetIsDashboard, attachDashboardView } from "./dashboard/dashboard-loader.js";
import { GridImpl } from "./grid.js";
import { loadPanels } from "./panels/panel-loader.js";
import { registerCommandSet } from "./ribbon/command-sets.js";
import type { CommandSet } from "./ribbon/command-spec.js";
import type { SheetwriteAddon } from "./types/addon.js";

/** Insert › Dashboard, after Charts. */
const DASHBOARD_COMMANDS: CommandSet = {
  groups: [
    {
      tab: "Insert",
      after: "charts",
      group: {
        id: "dashboard",
        label: "Dashboard",
        icon: "dashboard",
        layout: "flow",
        controls: [
          {
            kind: "button",
            id: "newDashboard",
            label: "New Dashboard",
            icon: "dashboard",
            availability: "newDashboard",
            large: true,
            run: (grid) => grid.actions.newDashboard(),
          },
          {
            kind: "button",
            id: "kpiCard",
            label: "KPI Card",
            icon: "kpiCard",
            availability: "newDashboard",
            large: true,
            run: async (grid) => (await loadPanels(grid)).openKpiPanel(grid),
            // A KPI card is a dashboard item over a data model measure.
            available: (grid) =>
              activeSheetIsDashboard(grid) &&
              (grid.store.getWorkbook().dataModel?.measures?.length ?? 0) > 0,
          },
        ],
      },
    },
  ],
};

/**
 * Show dashboard sheets and add Insert › Dashboard to the ribbon and toolbar.
 * Install it with `initSheetwrite({ addons: [dashboardsAddon()] })`; grids
 * created afterwards show their dashboards.
 *
 * @returns The add-on, named `"dashboards"`.
 */
export function dashboardsAddon(): SheetwriteAddon {
  return {
    name: "dashboards",
    setup() {
      registerCommandSet(DASHBOARD_COMMANDS);
    },
    grid({ grid }) {
      if (grid instanceof GridImpl) grid.showDashboards(attachDashboardView);
    },
  };
}
