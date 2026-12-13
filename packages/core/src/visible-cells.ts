import type { Grid } from "./types/grid.js";

/**
 * The cells a grid shows, in CSS pixels at zoom 1 from the sheet's first
 * cell, so code outside the grid (Insert › Chart) can place an object in view.
 * Rows are view rows.
 */
export interface VisibleCells {
  /**
   * The scrolling cells on screen and inside the browser window, frozen rows
   * and columns left out, once a side panel docks beside them: an open one
   * or one that opens now. `right` stops a pixel short of the docked panel's
   * edge. `right` and `bottom` are exclusive.
   */
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  /** Whether a side panel covers the cells instead of docking beside them, as on a phone. */
  readonly panelCovers: boolean;
  columnLeft(col: number): number;
  columnRight(col: number): number;
  /** The column under `x`. */
  columnAt(x: number): number;
  rowTop(row: number): number;
  rowBottom(row: number): number;
  /** The view row under `y`. */
  rowAt(y: number): number;
}

const readers = new WeakMap<Grid, () => VisibleCells>();

export function registerVisibleCells(grid: Grid, read: () => VisibleCells): void {
  readers.set(grid, read);
}

/** The cells `grid` shows now, measured on each call; undefined for a grid that registered no reader. */
export function visibleCellsOf(grid: Grid): VisibleCells | undefined {
  return readers.get(grid)?.();
}
