import type { CellAddress, Grid, Range } from "@sheetwrite/core";

import { fitColumnPixels, rowGutterWidth } from "../column-fit.js";

/*
 * How a showcase grid opens and how it shows what an action changed: the
 * columns fill the host, the view starts at the top left with a cell selected
 * (so the name box and formula bar read something), and changed cells tint
 * for a moment.
 */

/**
 * Below this share of their declared widths the columns stop shrinking and
 * the grid scrolls sideways instead: narrower cells cut their values.
 */
const MIN_COLUMN_SCALE = 0.85;

/**
 * Columns grow to at most this multiple of their declared widths: a sheet of
 * a few short columns keeps some empty letter columns rather than stretch a
 * label across half the screen.
 */
const MAX_COLUMN_SCALE = 1.8;

/**
 * Room left at the right edge for the grid's vertical scrollbar, so the last
 * column's right-aligned numbers are not under it: the widest classic
 * scrollbar (Windows, 17 px) plus a pixel.
 */
const SCROLLBAR_RESERVE = 18;

/**
 * Room left for the fade the site draws over a grid's far edge while the
 * sheet scrolls sideways (2.75rem, styles/showcase.css): every sheet has
 * columns past its data, so the fade is always there, and the last data
 * column ends before it.
 */
const EDGE_FADE_RESERVE = 44;

/** How long changed cells stay tinted: long enough to find, short enough not to linger. */
const FLASH_MS = 1500;

/**
 * Scale a sheet's declared column widths so they end at the host's right edge,
 * short of its scrollbar and fade, before the grid mounts. Past the declared
 * columns the grid pads the host with empty letter columns, so a shorter total
 * leaves those on show. A host too narrow for the columns keeps their widths,
 * and the grid scrolls.
 *
 * Call it on the workbook before mounting, not `grid.autoFitColumns` after:
 * that commits an undo step the reader never took.
 */
export function fitColumnsToHost(
  columns: { width: number }[],
  hostWidth: number,
  rowCount: number,
): void {
  const natural = columns.map((column) => column.width);
  const total = natural.reduce((sum, width) => sum + width, 0);
  const target = Math.min(
    Math.floor(hostWidth) - rowGutterWidth(rowCount) - SCROLLBAR_RESERVE - EDGE_FADE_RESERVE,
    Math.floor(total * MAX_COLUMN_SCALE),
  );
  if (target <= 0) return;
  const widths = fitColumnPixels(natural, target, {
    minimumScale: MIN_COLUMN_SCALE,
    belowMinimum: "keep",
    rounding: "widest",
  });
  if (widths === undefined) return;
  columns.forEach((column, index) => {
    column.width = widths[index] ?? column.width;
  });
}

/** Select `cell` (A1 of the active sheet by default) and scroll the grid to its top left. */
export function openAtTopLeft(grid: Grid, cell?: CellAddress): void {
  const addr = cell ?? { sheet: grid.getActiveSheet(), row: 0, col: 0 };
  grid.setSelection({ kind: "cell", addr });
  grid.scrollToCell({ sheet: addr.sheet, row: 0, col: 0 });
}

/**
 * Mark the cells a step names, in the grid's highlight colour (the site's
 * accent), until the returned function runs. Outside the undo history.
 */
export function markCells(grid: Grid, ranges: readonly Range[]): () => void {
  grid.highlightCells(ranges);
  return () => grid.highlightCells(null);
}

/**
 * Tint the cells an action changed for a moment, outside the undo history.
 * Returns a function that clears the tint at once (for dispose).
 */
export function flashCells(grid: Grid, ranges: readonly Range[]): () => void {
  grid.highlightCells(ranges);
  const timer = window.setTimeout(() => grid.highlightCells(null), FLASH_MS);
  return () => {
    window.clearTimeout(timer);
    grid.highlightCells(null);
  };
}
