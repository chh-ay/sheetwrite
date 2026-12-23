// Grid-internal: what a pivot update does after its change commits, in the
// same undo step (`DocumentController.commit`'s `join`): Excel's "Autofit
// column widths on update", whose widths are measured from the new output,
// which exists only once the change has committed, and the edits the "There's
// already data here" prompt makes. One undo reverts the pivot and both. Not
// public API; the pivot commands in panels/ call it, and pass the
// measurement (panels/pivot-fit-widths.ts), so the grid's own chunk carries
// only this seam.

import type { StepNumber } from "./history.js";
import type { Column } from "./types/cell.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { Grid } from "./types/grid.js";
import type { VisibleWindowView } from "./types/store.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

/** What a pivot's column widths are measured with. */
export interface FitMeasure {
  readonly context: CanvasRenderingContext2D;
  /** The canvas font of a cell in `style`. */
  readonly fontOf: (style: PaintedStyle) => string;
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
  joinToken(): StepNumber | null;
  /**
   * Fit the columns of `range`, on the active sheet, to the cells of
   * `range` as `widths` measures them, in the undo step `join` names, or in
   * a step of their own when it cannot join. Does nothing when no width
   * changes.
   */
  fitColumns(range: Range, join: StepNumber | null, widths: FitWidths): void;
  /** Commit `patches` in the undo step `join` names, or in one of their own when it cannot join. */
  commitJoined(patches: DocumentOp[], join: StepNumber | null): ApplyTransactionResult;
  /**
   * Undo the step `join` names and leave nothing to redo, as Excel's Cancel
   * does; nothing when another step came after it.
   */
  revertLast(join: StepNumber): void;
}

const hosts = new WeakMap<Grid, PivotFitHost>();

export function registerPivotFitHost(grid: Grid, host: PivotFitHost): void {
  hosts.set(grid, host);
}

/** `grid`'s host; undefined for a grid that registered none. */
export function pivotFitHostOf(grid: Grid): PivotFitHost | undefined {
  return hosts.get(grid);
}
