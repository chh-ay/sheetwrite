// Grid-internal: Excel's "Autofit column widths on update" for a pivot. The
// widths are measured from the pivot's new output, which exists only once
// its change has committed, so they commit next, into the same undo step
// (`DocumentController.commit`'s `join`): one undo reverts the pivot and its
// widths. Not public API; panels/pivot-update.ts is the only caller.

import type { Range } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";

export interface PivotFitHost {
  /** The token of the undo step the last local commit made; null once anything else changed history. */
  joinToken(): object | null;
  /**
   * Fit the columns of `range`, on the active sheet, to the cells of
   * `range`, in the undo step `join` names, or in a step of their own when
   * it cannot join. Does nothing when no width changes.
   */
  fitColumns(range: Range, join: object | null): void;
}

const hosts = new WeakMap<Grid, PivotFitHost>();

export function registerPivotFitHost(grid: Grid, host: PivotFitHost): void {
  hosts.set(grid, host);
}

/** `grid`'s host; undefined for a grid that registered none. */
export function pivotFitHostOf(grid: Grid): PivotFitHost | undefined {
  return hosts.get(grid);
}
