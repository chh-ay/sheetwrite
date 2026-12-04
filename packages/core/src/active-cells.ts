import type { SheetId } from "./types/coordinates.js";

/** A cell as a sheet row and column, as `Sheet.activeCell` holds it. */
interface SheetCell {
  readonly row: number;
  readonly col: number;
}

/** Keyed by grid; a store or a snapshot passed where a grid may be finds nothing. */
const readers = new WeakMap<object, () => ReadonlyMap<SheetId, SheetCell>>();

/**
 * Let a grid report its active cell on each sheet it has shown. It is view
 * state, kept out of the document: exports and saved snapshots read it here.
 */
export function registerActiveCells(
  grid: object,
  read: () => ReadonlyMap<SheetId, SheetCell>,
): void {
  readers.set(grid, read);
}

/**
 * `sheets` with the active cell `source` has now on each sheet it has shown,
 * as Excel saves each sheet's active cell, when `source` is a grid. Sheets
 * the grid never showed keep the active cell they were loaded with.
 */
export function withActiveCells<T extends { readonly id: SheetId; activeCell?: SheetCell }>(
  source: object,
  sheets: T[],
): T[] {
  const active = readers.get(source)?.();
  if (!active || active.size === 0) return sheets;

  return sheets.map((sheet) => {
    const cell = active.get(sheet.id);
    return cell ? { ...sheet, activeCell: { row: cell.row, col: cell.col } } : sheet;
  });
}
