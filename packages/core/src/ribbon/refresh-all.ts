// Excel's Refresh All (Data tab, and PivotTable Analyze › Refresh): every
// query output table, then every PivotTable, which may read those tables.

import { refreshAllPivots } from "../panels/pivot-update.js";
import { queryCommandsOf, queryRefreshRunning, toggleQueryRefresh } from "../query-commands.js";
import type { Grid } from "../types/grid.js";

const QUERIES_REFRESHED = "Queries refreshed.";
const QUERIES_REFRESHING = "Refreshing queries";

/** Whether Refresh All has something to refresh: a connected query session or a pivot. */
export function refreshAllAvailable(grid: Grid): boolean {
  return (
    queryCommandsOf(grid) !== undefined ||
    grid.store.getWorkbook().sheets.some((sheet) => (sheet.pivots?.length ?? 0) > 0)
  );
}

/**
 * Refresh every query, then every pivot. While the queries refresh, a second
 * press cancels them, and the pivots wait for the outcome.
 */
export function refreshAll(grid: Grid): void {
  if (queryCommandsOf(grid) === undefined) {
    refreshAllPivots(grid);
    return;
  }

  if (queryRefreshRunning(grid)) {
    // The running refresh reports its own cancellation.
    void toggleQueryRefresh(grid, null);
    return;
  }
  // Refresh All, pressed again, cancels, as Excel's Cancel Refresh does; the progress offers the same.
  const progress = grid.progress({
    message: QUERIES_REFRESHING,
    cancel: () => void toggleQueryRefresh(grid, null),
  });
  void toggleQueryRefresh(grid, null).then((outcome) => {
    progress.done(
      outcome === null
        ? { message: QUERIES_REFRESHED, kind: "success" }
        : { message: outcome, kind: "warning" },
    );
    refreshAllPivots(grid);
  });
}
