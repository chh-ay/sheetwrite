import type { Grid } from "./types/grid.js";

/**
 * The cells a grid shows, in CSS pixels at zoom 1 from the sheet's first
 * cell, so code outside the grid (Insert › Chart) can place an object in view.
 * Rows are view rows.
 */
export interface VisibleCells {
  /** The scrolling cells on screen, frozen rows and columns left out; `right` and `bottom` are exclusive. */
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  /** The width a side panel takes from the cells when it opens now: 0 while one is open, or when it covers the grid. */
  readonly panelWidth: number;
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
