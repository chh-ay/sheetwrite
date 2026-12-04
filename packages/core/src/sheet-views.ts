import type { SheetId } from "./types/coordinates.js";
import type { SheetSplit } from "./types/document.js";

/** A cell as a sheet row and column, as `Sheet.activeCell` holds it. */
interface SheetCell {
  readonly row: number;
  readonly col: number;
}

/** The view state a grid keeps for one sheet it has shown. */
export interface SheetView {
  /** The active cell, as a sheet row and column. */
  readonly activeCell?: SheetCell;
  /**
   * The split the grid shows now; null once the user removed it. Absent when
   * the grid kept the sheet's loaded split.
   */
  readonly split?: SheetSplit | null;
}

/** Keyed by grid; a store or a snapshot passed where a grid may be finds nothing. */
const readers = new WeakMap<object, () => ReadonlyMap<SheetId, SheetView>>();

/**
 * Let a grid report its view of each sheet it has shown: the active cell and
 * the split. It is view state, kept out of the document, as in Excel: exports
 * and saved snapshots read it here, and no undo step records it.
 */
export function registerSheetViews(
  grid: object,
  read: () => ReadonlyMap<SheetId, SheetView>,
): void {
  readers.set(grid, read);
}

/**
 * `sheets` with the view `source` has now of each sheet it has shown, as
 * Excel saves each sheet's active cell and split, when `source` is a grid.
 * Sheets the grid never showed keep the view they were loaded with.
 */
export function withSheetViews<
  T extends { readonly id: SheetId; activeCell?: SheetCell; split?: SheetSplit },
>(source: object, sheets: T[]): T[] {
  const views = readers.get(source)?.();
  if (!views || views.size === 0) return sheets;

  return sheets.map((sheet) => {
    const view = views.get(sheet.id);
    if (!view) return sheet;

    const viewed = { ...sheet };
    if (view.activeCell) viewed.activeCell = { row: view.activeCell.row, col: view.activeCell.col };
    if (view.split === null) delete viewed.split;
    else if (view.split) viewed.split = structuredClone(view.split);
    return viewed;
  });
}
