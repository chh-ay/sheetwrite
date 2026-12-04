// Grid-internal: Excel's "Autofit column widths on update" for a pivot. The
// widths are measured from the pivot's new output, which exists only once
// its change has committed, so they commit next, into the same undo step
// (`DocumentController.commit`'s `join`): one undo reverts the pivot and its
// widths. Not public API; panels/pivot-update.ts is the only caller, and
// passes the measurement (panels/pivot-fit-widths.ts), so the grid's own
// chunk carries only this seam.

import type { CellStyle, Column } from "./types/cell.js";
import type { Range } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";
import type { VisibleWindowView } from "./types/store.js";

/** What a pivot's column widths are measured with. */
export interface FitMeasure {
  readonly context: CanvasRenderingContext2D;
  /** The canvas font of a cell in `style`. */
  readonly fontOf: (style: CellStyle) => string;
  /** Pixels added to a text's width, as the grid pads a cell. */
  readonly padding: number;
  /** Text widths by font and text, kept by the grid across edits. */
  readonly cache: Map<string, number>;
}

/** The width each column of `view` needs; `columns[i]` is the sheet column of `view.cols[i]`. */
export type FitWidths = (
  view: VisibleWindowView,
  columns: readonly Column[],
  measure: FitMeasure,
) => Float64Array;

export interface PivotFitHost {
  /** The token of the undo step the last local commit made; null once anything else changed history. */
  joinToken(): object | null;
  /**
   * Fit the columns of `range`, on the active sheet, to the cells of
   * `range` as `widths` measures them, in the undo step `join` names, or in
   * a step of their own when it cannot join. Does nothing when no width
   * changes.
   */
  fitColumns(range: Range, join: object | null, widths: FitWidths): void;
}

const hosts = new WeakMap<Grid, PivotFitHost>();

export function registerPivotFitHost(grid: Grid, host: PivotFitHost): void {
  hosts.set(grid, host);
}

/** `grid`'s host; undefined for a grid that registered none. */
export function pivotFitHostOf(grid: Grid): PivotFitHost | undefined {
  return hosts.get(grid);
}
